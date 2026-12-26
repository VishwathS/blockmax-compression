//! Readers of `sb_containers_res_simd`: the bytes and the steps of `sb_containers_res`, with
//! the document reader vectorised (AVX2 and BMI2). CPUs without them take a scalar path.
//!
//! The central instruction is `pdep`: it hands out the low bits of a number, in order, to the
//! places where a mask has ones. It turns packed 4-bit widths and packed residuals into bytes,
//! and in a superblock with a bitmap it puts each residual directly into its document's slot.

use super::{sb_containers_res, sb_containers_simd};
use crate::access::probe::Probe;
use crate::access::timed::{PAD, Scores, Stored, Tally, Timed, bits, bump, load};
use crate::access::{Cursor, Geometry, Layout};
use crate::bs1::formats::bic_pfor32_sbd_dir::word;
use crate::bs1::formats::sb_containers::ENTRY;
use crate::bs1::{Bs1Format, Posting, formats};

pub struct Reader;

/// The bytes are those of `sb_containers_res`, so the counts are too.
impl Layout for Reader {
    fn format(&self) -> &'static dyn Bs1Format {
        &formats::sb_containers_res_simd::SbContainersResSimd
    }
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
        sb_containers_res::Reader.read_maxima(g, p)
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        sb_containers_res::Reader.cursor(g)
    }
}

// ---------------- the timed reader: the same steps without logging ----------------

/// Where everything of a term's current chunk is.
struct Chunk {
    entries: usize,
    /// Chunk number the fields below describe.
    number: u32,
    /// All zero if the term does not have the chunk.
    occupied: [u64; 4],
    ranks: [u16; 4],
    /// Start of the chunk's maxima and counts in the superblock level.
    maxima_at: usize,
    counts_at: usize,
    /// Start of the chunk's containers and of its bit stream in the document level.
    containers_at: usize,
    stream_at: usize,
    /// Container bytes before each rank (at most 256 * 16).
    containers: [u16; 257],
    /// By rank: 16 * (first bit of the residuals, from the start of the stream) + width.
    /// A chunk has at most 256 * 128 * 8 bits, so this fits easily.
    runs: [u32; 256],
}

/// Where one superblock is in the document level, and its maximum.
struct Place {
    /// First byte of the container.
    container: usize,
    /// Number of postings.
    k: usize,
    /// First bit of the residuals, from the start of the level, and bits per residual.
    bit: usize,
    width: usize,
    max: u8,
}

impl Chunk {
    fn new() -> Self {
        Self {
            entries: usize::MAX,
            number: u32::MAX,
            occupied: [0; 4],
            ranks: [0; 4],
            maxima_at: 0,
            counts_at: 0,
            containers_at: 0,
            stream_at: 0,
            containers: [0; 257],
            runs: [0; 256],
        }
    }

    /// Whether the term has postings in superblock `j` of the current chunk.
    #[inline(always)]
    fn has(&self, j: u32) -> bool {
        self.occupied[j as usize % 256 / 64] >> (j % 64) & 1 == 1
    }

    /// Superblock `j`, which must be occupied (see [`Self::has`]).
    #[inline(always)]
    fn place(&self, t: &Stored, j: u32) -> Place {
        let (i, bit) = (j as usize % 256 / 64, j % 64);
        let below = self.occupied[i] & ((1 << bit) - 1);
        let rank = usize::from(self.ranks[i]) + below.count_ones() as usize;
        let run = self.runs[rank];
        Place {
            container: self.containers_at + usize::from(self.containers[rank]),
            k: usize::from(t.sbs[self.counts_at + rank]) + 1,
            bit: 8 * self.stream_at + (run >> 4) as usize,
            width: (run & 15) as usize,
            max: t.sbs[self.maxima_at + rank],
        }
    }

    /// Makes chunk `number` the current one. `simd` promises the features of [`avx2`].
    /// Always inlined, so that the copy in `avx2::enter` is compiled with those features.
    #[inline(always)]
    fn enter<const C: bool>(
        &mut self,
        t: &Stored,
        number: u32,
        sb: usize,
        simd: bool,
        tally: &mut Tally,
    ) {
        self.number = number;
        self.occupied = [0; 4];
        let b = &t.sbs[..];
        if b.len() == PAD {
            return;
        }
        if self.entries == usize::MAX {
            self.entries = usize::from(u16::from_le_bytes([b[0], b[1]]));
        }
        let (mut lo, mut hi) = (0, self.entries);
        let at = loop {
            if lo == hi {
                return;
            }
            let mid = (lo + hi) / 2;
            let at = 2 + ENTRY * mid;
            match u32::from(u16::from_le_bytes([b[at], b[at + 1]])).cmp(&number) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => break at,
            }
        };
        let n = usize::from(b[at + 2]) + 1;
        if C {
            // The chunk's superblock numbers and maxima.
            tally.positions += n as u64;
            tally.impacts += n as u64;
        }
        let body = word(b, at + 3) as usize;
        if n < 32 {
            for &l in &b[body..body + n] {
                self.occupied[usize::from(l) / 64] |= 1 << (l % 64);
            }
        } else {
            for (i, o) in self.occupied.iter_mut().enumerate() {
                *o = load(b, body + 8 * i);
            }
        }
        for i in 1..4 {
            self.ranks[i] = self.ranks[i - 1] + self.occupied[i - 1].count_ones() as u16;
        }
        self.maxima_at = body + n.min(32);
        self.counts_at = self.maxima_at + n;
        self.containers_at = word(b, at + 7) as usize;
        self.sums(t, n, sb, simd);
    }

    /// Fills `containers`, `runs` and `stream_at` from the `n` counts and the widths. Items
    /// past rank `n` may get arbitrary numbers.
    #[inline(always)]
    fn sums(&mut self, t: &Stored, n: usize, sb: usize, simd: bool) {
        #[cfg(target_arch = "x86_64")]
        if simd {
            // SAFETY: the caller promises the features.
            return unsafe { avx2::sums(self, t, n, sb) };
        }
        let _ = simd;
        let counts = &t.sbs[self.counts_at..self.counts_at + n];
        for (i, &count) in counts.iter().enumerate() {
            let size = (u16::from(count) + 1).min(sb as u16 / 8);
            self.containers[i + 1] = self.containers[i] + size;
        }
        // The widths start where the containers end.
        let widths_at = self.containers_at + usize::from(self.containers[n]);
        let (mut stored, mut bit) = (0, 0);
        for (run, &count) in self.runs.iter_mut().zip(counts) {
            let mut width = 0;
            // A superblock with one document has no width.
            if count > 0 {
                width = u32::from(t.docs[widths_at + stored / 2] >> (4 * (stored % 2)) & 15);
                stored += 1;
            }
            *run = bit << 4 | width;
            bit += (u32::from(count) + 1) * width;
        }
        self.stream_at = widths_at + stored.div_ceil(2);
    }
}

/// Adds the values of a superblock with 2 or more documents, one at a time.
fn add_scalar(docs: &[u8], p: &Place, sb: usize, w: u16, acc: &mut Scores) {
    let value = |i: usize| u16::from(p.max) - bits(docs, p.bit + i * p.width, p.width) as u16;
    if p.k < sb / 8 {
        for (i, &x) in docs[p.container..p.container + p.k].iter().enumerate() {
            bump(&mut acc[usize::from(x) % 128], w, value(i));
        }
    } else {
        let bitmap = &docs[p.container..p.container + sb / 8];
        let set = (0..sb).filter(|&x| bitmap[x / 8] >> (x % 8) & 1 == 1);
        for (i, x) in set.enumerate() {
            bump(&mut acc[x], w, value(i));
        }
    }
}

/// Counts a superblock with `k` documents. One document has no residual to decode.
#[inline(always)]
fn count<const C: bool>(k: usize, tally: &mut Tally) {
    if C {
        tally.positions += k as u64;
        tally.impacts += if k > 1 { k as u64 } else { 0 };
    }
}

/// One document: a single offset byte (sb / 8 is at least 4), and the value is the maximum.
#[inline(always)]
fn add_single(docs: &[u8], p: &Place, w: u16, acc: &mut Scores) {
    let x = usize::from(docs[p.container]);
    bump(&mut acc[x % 128], w, u16::from(p.max));
}

pub struct State {
    /// True only if the CPU has the features that [`avx2`] needs.
    simd: bool,
    chunk: Chunk,
    /// State of the `sb_containers_simd` reader, which does the maxima.
    maxima: sb_containers_simd::State,
}

impl Timed for Reader {
    type State = State;
    const NAME: &'static str = "sb_containers_res_simd";
    fn state(g: Geometry) -> State {
        State {
            #[cfg(target_arch = "x86_64")]
            simd: avx2::available(),
            #[cfg(not(target_arch = "x86_64"))]
            simd: false,
            chunk: Chunk::new(),
            maxima: sb_containers_simd::Reader::state(g),
        }
    }
    fn reset(s: &mut State) {
        s.chunk.entries = usize::MAX;
        s.chunk.number = u32::MAX;
        sb_containers_simd::Reader::reset(&mut s.maxima);
    }
    fn maxima<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut State,
        w: u16,
        ub: &mut [u16],
        n: &mut Tally,
    ) {
        sb_containers_simd::Reader::maxima::<C>(t, g, &mut s.maxima, w, ub, n);
    }
    #[inline]
    fn read<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut State,
        j: u32,
        w: u16,
        acc: &mut Scores,
        tally: &mut Tally,
    ) {
        let (sb, chunk) = (g.sb as usize, &mut s.chunk);
        #[cfg(target_arch = "x86_64")]
        if s.simd {
            if chunk.number != j / 256 {
                // SAFETY: `simd` is true only if the CPU has the features.
                unsafe { avx2::enter::<C>(chunk, t, j / 256, sb, tally) };
            }
            // Empty superblocks stop here, before any call.
            if chunk.has(j) {
                // SAFETY: as above.
                unsafe { avx2::add::<C>(chunk, t, sb, j, w, acc, tally) };
            }
            return;
        }
        if chunk.number != j / 256 {
            chunk.enter::<C>(t, j / 256, sb, false, tally);
        }
        if !chunk.has(j) {
            return;
        }
        let place = chunk.place(t, j);
        count::<C>(place.k, tally);
        if place.k == 1 {
            add_single(&t.docs, &place, w, acc);
        } else {
            add_scalar(&t.docs, &place, sb, w, acc);
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    use std::arch::x86_64::*;

    use super::{Chunk, add_single, count};
    use crate::access::timed::{Scores, Stored, Tally, bump, load};

    pub fn available() -> bool {
        is_x86_feature_detected!("avx2")
            && is_x86_feature_detected!("bmi2")
            && is_x86_feature_detected!("popcnt")
    }

    /// A one in the lowest bit of every byte. Times x < 256, it is x in every byte.
    const ONES: u64 = 0x0101_0101_0101_0101;

    /// For each bitmap byte, the word whose byte `i` is 0xFF if bit `i` is set, else 0.
    static SLOTS: [u64; 256] = slots();

    const fn slots() -> [u64; 256] {
        let mut table = [0; 256];
        let mut byte = 0;
        while byte < 256 {
            let mut slot = 0;
            while slot < 8 {
                table[byte] |= ((byte >> slot & 1) as u64 * 0xff) << (8 * slot);
                slot += 1;
            }
            byte += 1;
        }
        table
    }

    /// 64 bits from bit `bit` on. A single load has only 57 after the largest shift, too few
    /// for 8 residuals of 8 bits, so a second one starts a byte later; they agree where they
    /// overlap. Reads at most 9 bytes from the byte of `bit` on.
    #[inline(always)]
    fn window(docs: &[u8], bit: usize) -> u64 {
        let shift = bit % 8;
        load(docs, bit / 8) >> shift | load(docs, bit / 8 + 1) << (8 - shift)
    }

    #[target_feature(enable = "avx2,bmi2,popcnt")]
    pub fn enter<const C: bool>(
        c: &mut Chunk,
        t: &Stored,
        number: u32,
        sb: usize,
        tally: &mut Tally,
    ) {
        c.enter::<C>(t, number, sb, true, tally);
    }

    /// Running sums of 8 items: add the vector moved by 1, 2 and 4 items.
    #[inline]
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    fn running_sums(x: __m128i) -> __m128i {
        let x = _mm_add_epi16(x, _mm_slli_si128::<2>(x));
        let x = _mm_add_epi16(x, _mm_slli_si128::<4>(x));
        _mm_add_epi16(x, _mm_slli_si128::<8>(x))
    }

    /// `Chunk::sums`, 8 superblocks at a time. The loads of counts run at most 7 bytes past
    /// the last one, into the next chunk or the padding; those of widths start at most at
    /// the end of the widths.
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    pub fn sums(c: &mut Chunk, t: &Stored, n: usize, sb: usize) {
        let counts = |i: usize| _mm_cvtsi64_si128(load(&t.sbs, c.counts_at + i) as i64);
        let one = _mm_set1_epi16(1);

        // First the containers, because the widths start where they end.
        let limit = _mm_set1_epi16(sb as i16 / 8);
        let last_item = _mm_set1_epi16(0x0f0e);
        let mut before = _mm_setzero_si128();
        for i in (0..n).step_by(8) {
            let docs = _mm_add_epi16(_mm_cvtepu8_epi16(counts(i)), one);
            let x = running_sums(_mm_min_epu16(docs, limit));
            let out: &mut [u16; 8] = (&mut c.containers[i + 1..i + 9]).try_into().unwrap();
            // SAFETY: `out` is 16 bytes; no alignment is needed.
            unsafe { _mm_storeu_si128(out.as_mut_ptr().cast(), _mm_add_epi16(x, before)) };
            before = _mm_add_epi16(before, _mm_shuffle_epi8(x, last_item));
        }

        let widths_at = c.containers_at + usize::from(c.containers[n]);
        let mut stored = 0;
        let mut before = _mm256_setzero_si256();
        for i in (0..n).step_by(8) {
            let counts = counts(i);
            // 0x0F in the byte of every superblock that has a width.
            let single = _mm_cmpeq_epi8(counts, _mm_setzero_si128());
            let mask = _mm_cvtsi128_si64(_mm_andnot_si128(single, _mm_set1_epi8(15))) as u64;
            // Drop the superblocks after the last one, which would spoil `stored`.
            let mask = _bzhi_u64(mask, 8 * (n - i).min(8) as u32);
            // 8 widths are 32 bits, and a load has at least 60 after the shift.
            let packed = load(&t.docs, widths_at + stored / 2) >> (4 * (stored % 2));
            let widths = _mm_cvtsi64_si128(_pdep_u64(packed, mask) as i64);
            stored += mask.count_ones() as usize / 4;

            // Bits of residuals per superblock. The sums of 8 fit in 16 bits (at most
            // 8 * 128 * 8), those of the chunk do not.
            let widths = _mm_cvtepu8_epi16(widths);
            let size = _mm_mullo_epi16(_mm_add_epi16(_mm_cvtepu8_epi16(counts), one), widths);
            let x = running_sums(size);
            // Without its own size, each sum is what comes before the superblock.
            let first = _mm256_cvtepu16_epi32(_mm_sub_epi16(x, size));
            let first = _mm256_slli_epi32::<4>(_mm256_add_epi32(first, before));
            let run = _mm256_or_si256(first, _mm256_cvtepu16_epi32(widths));
            let out: &mut [u32; 8] = (&mut c.runs[i..i + 8]).try_into().unwrap();
            // SAFETY: `out` is 32 bytes; no alignment is needed.
            unsafe { _mm256_storeu_si256(out.as_mut_ptr().cast(), run) };
            let total = _mm256_set1_epi32(_mm_extract_epi16::<7>(x));
            before = _mm256_add_epi32(before, total);
        }
        c.stream_at = widths_at + stored.div_ceil(2);
    }

    /// Adds the values of superblock `j`, which must be occupied. Every load of residuals
    /// starts at most at the end of the superblock's own, so [`window`] stays in the padding.
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    pub fn add<const C: bool>(
        c: &Chunk,
        t: &Stored,
        sb: usize,
        j: u32,
        w: u16,
        acc: &mut Scores,
        tally: &mut Tally,
    ) {
        let docs = &t.docs[..];
        let p = c.place(t, j);
        count::<C>(p.k, tally);
        if p.k == 1 {
            return add_single(docs, &p, w, acc);
        }
        let max = ONES * u64::from(p.max);
        // The low `width` bits of every byte.
        let fields = ONES * ((1 << p.width) - 1);
        let mut bit = p.bit;
        if p.k < sb / 8 {
            for positions in docs[p.container..p.container + p.k].chunks(8) {
                // Past the last value there may be a residual above the maximum. Its borrow
                // only reaches higher bytes, which are not used either.
                let residuals = _pdep_u64(window(docs, bit), fields);
                let mut values = max.wrapping_sub(residuals);
                bit += 8 * p.width;
                for &x in positions {
                    bump(&mut acc[usize::from(x) % 128], w, (values & 0xff) as u16);
                    values >>= 8;
                }
            }
            return;
        }
        let w = _mm256_set1_epi16(w as i16);
        let bitmap = docs[p.container..p.container + sb / 8].as_chunks::<2>().0;
        for (out, pair) in acc[..sb].as_chunks_mut::<16>().0.iter_mut().zip(bitmap) {
            // The values of 8 documents, with a zero for those without a posting.
            let [lo, hi] = pair.map(|byte| {
                let slots = SLOTS[usize::from(byte)];
                let mask = slots & fields;
                let residuals = _pdep_u64(window(docs, bit), mask);
                // One bit of the mask per bit of residuals.
                bit += mask.count_ones() as usize;
                // No borrow: a residual is at most the maximum, and 0 in an empty slot.
                (max & slots).wrapping_sub(residuals) as i64
            });
            let values = _mm256_cvtepu8_epi16(_mm_set_epi64x(hi, lo));
            let add = _mm256_mullo_epi16(values, w);
            let out: *mut __m256i = out.as_mut_ptr().cast();
            // SAFETY: `out` points to 16 u16, which are 32 bytes; no alignment is needed.
            unsafe { _mm256_storeu_si256(out, _mm256_adds_epu16(_mm256_loadu_si256(out), add)) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::timed::replay;
    use crate::access::{Occupied, Term};
    use crate::bs1::formats::sb_containers_res::tests::edge_lists;
    use crate::bs1::superblock_maxima;

    /// Bounds, scores of every superblock and tally of one replay over all superblocks.
    fn run(g: Geometry, terms: &[(&Stored, u16)], simd: bool) -> (Vec<u16>, Vec<u16>, Tally) {
        let all: Vec<u32> = (0..g.superblocks() as u32).collect();
        let mut states: Vec<_> = terms.iter().map(|_| Reader::state(g)).collect();
        for s in &mut states {
            // Only ever switches the fast path off.
            s.simd &= simd;
        }
        let (mut ub, mut scores, mut n) = (vec![0; all.len()], Vec::new(), Tally::default());
        replay::<Reader, true>(g, terms, &all, &mut states, &mut ub, &mut n, |acc| {
            scores.extend_from_slice(&acc[..g.sb as usize]);
        });
        (ub, scores, n)
    }

    /// Checks both paths of the timed reader and the counting reader against the postings.
    fn check(g: Geometry, lists: &[(Vec<Posting>, u16)]) {
        let all: Vec<u32> = (0..g.superblocks() as u32).collect();
        let mut ub = vec![0; g.superblocks()];
        let mut scores = vec![0; g.superblocks() * g.sb as usize];
        let mut tally = Tally::default();
        let mut stored = Vec::new();
        for (list, w) in lists {
            for (j, m) in superblock_maxima(list, g.sb) {
                bump(&mut ub[j as usize], *w, u16::from(m));
            }
            for &(d, v) in list {
                bump(&mut scores[d as usize], *w, u16::from(v));
            }
            let index = Occupied::new(g, list);
            // `Term` panics if the counting reader gives a wrong answer.
            let mut t = Term::new(g, &Reader, list, &index);
            for items in [t.maxima().items, t.query(&all).with_empty.items] {
                tally.positions += items.positions;
                tally.impacts += items.impacts;
            }
            stored.push(Stored::new(t.encoded()));
        }
        let terms: Vec<_> = stored.iter().zip(lists.iter().map(|l| l.1)).collect();
        let want = (ub, scores, tally);
        assert!(run(g, &terms, false) == want, "scalar path, sb {}", g.sb);
        assert!(run(g, &terms, true) == want, "fast path, sb {}", g.sb);
    }

    fn value(d: u32) -> u8 {
        (d.wrapping_mul(2_654_435_761) >> 24) as u8 % 255 + 1
    }

    /// Adds `k` documents to superblock `j`, spread over it, with maximum 255 and residuals
    /// that need exactly `width` bits (the smallest value is 1 for width 8).
    fn push(p: &mut Vec<Posting>, sb: u32, j: u32, k: u32, width: u32) {
        let range = ((1 << width) - 1).min(254);
        // 5 is odd, so all the slots differ.
        let mut own: Vec<u32> = (0..k).map(|i| (5 * i + j) % sb).collect();
        own.sort_unstable();
        p.extend(own.iter().enumerate().map(|(i, x)| {
            let d = j * sb + x;
            let residual = match i {
                0 => range,
                1 => 0,
                _ => u32::from(value(d)) % (range + 1),
            };
            (d, 255 - residual as u8)
        }));
    }

    #[test]
    fn all_readers_on_edge_cases() {
        #[cfg(target_arch = "x86_64")]
        if !avx2::available() {
            eprintln!("SKIPPED the fast path: no AVX2 or BMI2");
        }
        // Includes chunks of 31, 32 and 256 superblocks, and maximum 255 with minimum 1.
        for sb in [32, 64, 128] {
            let (docs, lists) = edge_lists(sb);
            for list in lists {
                check(Geometry { docs, sb }, &[(list, 1)]);
            }
        }
    }

    #[test]
    fn every_width_at_every_start_bit() {
        for sb in [32, 64, 128] {
            let (mut p, mut cases) = (Vec::new(), Vec::new());
            // Superblock number, and bits used so far in the chunk.
            let (mut j, mut used) = (0u32, 0u32);
            for width in 0..=8 {
                for start in 0..8 {
                    for k in [2, sb / 8 - 1, sb / 8, sb / 8 + 1, sb] {
                        if j % 256 > 253 {
                            j = j.next_multiple_of(256);
                        }
                        if j % 256 == 0 {
                            used = 0;
                        }
                        // One-bit residuals up to the start bit, the case, one document.
                        let fill = 8 + (start + 8 - used % 8) % 8;
                        push(&mut p, sb, j, fill, 1);
                        push(&mut p, sb, j + 1, k, width);
                        p.push(((j + 2) * sb + k % sb, value(j)));
                        cases.push((j + 1, start, width, k));
                        used += fill + k * width;
                        j += 3;
                    }
                }
            }
            let g = Geometry { docs: j * sb, sb };
            // The list really has these cases.
            let t = Stored::new(&Reader.format().encode(g.docs, sb, &p));
            let mut c = Chunk::new();
            for (j, start, width, k) in cases {
                if c.number != j / 256 {
                    c.enter::<false>(&t, j / 256, sb as usize, false, &mut Tally::default());
                }
                let place = c.place(&t, j);
                let got = (place.bit % 8, place.width, place.k);
                assert_eq!(got, (start as usize, width as usize, k as usize));
            }
            check(g, &[(p, 1)]);
        }
    }

    /// Every pattern of one-document superblocks among 8 neighbours, so they come before,
    /// between and after others, and the number of widths is odd or even.
    #[test]
    fn every_pattern_of_single_documents() {
        for sb in [32, 64, 128] {
            let mut p = Vec::new();
            for j in 0..256 * 8 {
                if (j / 8) >> (j % 8) & 1 == 1 {
                    p.push((j * sb + j % sb, value(j)));
                } else {
                    push(&mut p, sb, j, 2 + j % 11, j % 9);
                }
            }
            check(
                Geometry {
                    docs: 256 * 8 * sb,
                    sb,
                },
                &[(p, 3)],
            );
        }
    }

    /// Chunks of every small size, so that the last group of 8 is cut everywhere, followed
    /// by the bytes of another chunk.
    #[test]
    fn every_short_chunk() {
        for sb in [32, 64, 128] {
            let mut p = Vec::new();
            for n in 1..=41 {
                for i in 0..n {
                    let j = 256 * (n - 1) + 6 * i + 1;
                    if (i + n) % 3 == 0 {
                        p.push((j * sb, value(j)));
                    } else {
                        push(&mut p, sb, j, 2 + (i + n) % 9, i % 9);
                    }
                }
            }
            check(
                Geometry {
                    docs: 41 * 256 * sb,
                    sb,
                },
                &[(p, 1)],
            );
        }
    }

    #[test]
    fn full_empty_and_saturating_terms() {
        for sb in [32, 64, 128] {
            // Full chunks have the largest sums; the last superblock is cut short.
            let docs = 2 * 256 * sb + 40 * sb + 3;
            let g = Geometry { docs, sb };
            let list = |step| (0..docs).step_by(step).map(|d| (d, value(d))).collect();
            // Width 8 everywhere: the most bits a chunk can have.
            let widest = (0..docs).map(|d| (d, if d % 2 == 0 { 255 } else { 1 }));
            check(g, &[(vec![], 5), (widest.collect(), 1)]);
            check(g, &[(list(1), 200), (list(3), 250), (list(2), 257)]);
        }
    }
}
