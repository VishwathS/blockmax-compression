//! Readers of `sb_containers_nibbles_implied`: as in `sb_containers_nibbles`, but the value of
//! a superblock with one document is the superblock's maximum, and no value byte is read.
//!
//! The timed reader joins the halves with AVX2 and BMI2, 16 values at a time, and has a
//! scalar path for CPUs without them. Its parts are adapted copies of the private ones of
//! `sb_containers_nibbles`.

use super::{sb_containers, sb_containers_simd};
use crate::access::probe::{Level, Probe};
use crate::access::timed::{PAD, Scores, Stored, Tally, Timed, bits, bump, load};
use crate::access::{Cursor, Geometry, Layout};
use crate::bs1::formats::bic_pfor32_sbd_dir::word;
use crate::bs1::formats::sb_containers::{ENTRY, push_postings};
use crate::bs1::formats::sb_containers_nibbles::{high_width, join};
use crate::bs1::formats::sb_containers_nibbles_implied::stored_values;
use crate::bs1::{Bs1Format, Posting, formats};
use Level::{Documents, Superblocks};

/// On entering a chunk of 256 superblocks, its numbers, maxima and counts give the place of
/// every container and of both halves of the stored values. Later reads in the chunk touch
/// only a container and those halves, or only a container if the superblock has one document.
pub struct Reader;

struct CountedChunk {
    number: u32,
    locals: Vec<u8>,
    maxima: Vec<u8>,
    counts: Vec<u8>,
    blocks_at: usize,
}

struct ContainerCursor {
    g: Geometry,
    entries: Option<usize>,
    chunk: Option<CountedChunk>,
    /// Chunk number known to be absent.
    absent: Option<u32>,
}

/// Superblock numbers of a chunk with `n` of them whose body starts at `at`, and their end.
fn chunk_numbers(p: &mut Probe, at: usize, n: usize) -> (Vec<u8>, usize) {
    if n < 32 {
        return (p.get(Superblocks, at..at + n).to_vec(), at + n);
    }
    let bitmap = p.get(Superblocks, at..at + 32);
    let set = (0..=255u8).filter(|&i| bitmap[usize::from(i) / 8] >> (i % 8) & 1 == 1);
    (set.collect(), at + 32)
}

impl Cursor for ContainerCursor {
    fn read(&mut self, p: &mut Probe, j: u32, out: &mut Vec<Posting>) {
        if p.len(Superblocks) == 0 {
            return;
        }
        let sb = self.g.sb as usize;
        let number = j / 256;
        if self.absent == Some(number) {
            return;
        }
        if self.chunk.as_ref().is_none_or(|c| c.number != number) {
            let entries = *self.entries.get_or_insert_with(|| {
                usize::from(u16::from_le_bytes(
                    p.get(Superblocks, 0..2).try_into().unwrap(),
                ))
            });
            let (mut lo, mut hi) = (0, entries);
            let mut found = None;
            while lo < hi {
                let mid = (lo + hi) / 2;
                let at = 2 + ENTRY * mid;
                let e = p.get(Superblocks, at..at + 2);
                p.items.directory += 1;
                match u32::from(u16::from_le_bytes([e[0], e[1]])).cmp(&number) {
                    std::cmp::Ordering::Less => lo = mid + 1,
                    std::cmp::Ordering::Greater => hi = mid,
                    std::cmp::Ordering::Equal => {
                        found = Some(at);
                        break;
                    }
                }
            }
            let Some(at) = found else {
                self.absent = Some(number);
                return;
            };
            let e = p.get(Superblocks, at..at + ENTRY);
            let n = usize::from(e[2]) + 1;
            let (locals, at) = chunk_numbers(p, word(e, 3) as usize, n);
            // The maxima give the widths and the values of one-document superblocks, the
            // counts the lengths. Every count is needed to find where the halves start.
            let maxima = p.get(Superblocks, at..at + n).to_vec();
            let counts = p.get(Superblocks, at + n..at + 2 * n).to_vec();
            p.items.positions += n as u64;
            p.items.impacts += n as u64;
            p.items.directory += n as u64;
            self.chunk = Some(CountedChunk {
                number,
                locals,
                maxima,
                counts,
                blocks_at: word(e, 7) as usize,
            });
        }
        let c = self.chunk.as_ref().unwrap();
        let Ok(rank) = c.locals.binary_search(&((j % 256) as u8)) else {
            return;
        };
        let size = |c: &u8| (usize::from(*c) + 1).min(sb / 8);
        let stored = |c: &u8| stored_values(*c);
        let at = c.blocks_at + c.counts[..rank].iter().map(size).sum::<usize>();
        let container = p.get(Documents, at..at + size(&c.counts[rank]));
        let max = c.maxima[rank];
        let k = stored(&c.counts[rank]);
        if k == 0 {
            // One document: its value is the maximum, which was decoded with the chunk.
            p.items.positions += 1;
            push_postings(out, j * self.g.sb, self.g.sb, container, &[max]);
            return;
        }
        let lows_at = c.blocks_at + c.counts.iter().map(size).sum::<usize>();
        let highs_at = lows_at + c.counts.iter().map(stored).sum::<usize>().div_ceil(2);
        // Stored values, and bits of high halves, of the earlier superblocks.
        let first = c.counts[..rank].iter().map(stored).sum::<usize>();
        let earlier = c.counts[..rank].iter().zip(&c.maxima);
        let bit = earlier
            .map(|(c, &m)| stored(c) * high_width(m))
            .sum::<usize>();
        let width = high_width(max);

        let lows = lows_at + first / 2..lows_at + (first + k).div_ceil(2);
        let lows = p.get(Documents, lows);
        // Without high halves no byte is read, even if `bit` is in the middle of one.
        let highs = if width == 0 {
            &[]
        } else {
            let range = highs_at + bit / 8..highs_at + (bit + k * width).div_ceil(8);
            p.get(Documents, range)
        };
        p.items.positions += k as u64;
        p.items.impacts += k as u64;
        let values = join(lows, first % 2, highs, bit % 8, width, k);
        push_postings(out, j * self.g.sb, self.g.sb, container, &values);
    }
    fn forget(&mut self) {
        self.entries = None;
        self.chunk = None;
        self.absent = None;
    }
}

impl Layout for Reader {
    fn format(&self) -> &'static dyn Bs1Format {
        &formats::sb_containers_nibbles_implied::SbContainersNibblesImplied
    }
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
        // The superblock level is the one of `sb_containers`; that reader touches nothing else.
        sb_containers::Reader.read_maxima(g, p)
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        Box::new(ContainerCursor {
            g,
            entries: None,
            chunk: None,
            absent: None,
        })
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
    /// Start of the chunk's containers, low halves and high halves in the document level.
    containers_at: usize,
    lows_at: usize,
    highs_at: usize,
    /// Container bytes, stored values and bits of high halves before each rank. A chunk has
    /// at most 256 * 128 = 32,768 values, but up to 4 times as many bits.
    containers: [u16; 257],
    stored: [u16; 257],
    bits: [u32; 257],
    /// Bits per high half and maximum, by rank.
    widths: [u8; 256],
    maxima: [u8; 256],
}

/// Where one superblock is in the document level.
struct Place {
    /// First byte of the container.
    container: usize,
    /// Number of stored values: 0 if there is one document, else the number of documents.
    k: usize,
    /// First low half, counted in half-bytes from the start of the level.
    low: usize,
    /// First bit of the high halves, from the start of the level.
    high: usize,
    width: usize,
}

impl Chunk {
    fn new() -> Self {
        Self {
            entries: usize::MAX,
            number: u32::MAX,
            occupied: [0; 4],
            ranks: [0; 4],
            containers_at: 0,
            lows_at: 0,
            highs_at: 0,
            containers: [0; 257],
            stored: [0; 257],
            bits: [0; 257],
            widths: [0; 256],
            maxima: [0; 256],
        }
    }

    /// Whether the term has postings in superblock `j` of the current chunk.
    #[inline(always)]
    fn has(&self, j: u32) -> bool {
        self.occupied[j as usize % 256 / 64] >> (j % 64) & 1 == 1
    }

    /// Rank of superblock `j`, which must be occupied (see [`Self::has`]).
    #[inline(always)]
    fn rank(&self, j: u32) -> usize {
        let (i, bit) = (j as usize % 256 / 64, j % 64);
        let below = self.occupied[i] & ((1 << bit) - 1);
        usize::from(self.ranks[i]) + below.count_ones() as usize
    }

    /// The superblock with rank `rank`.
    #[inline(always)]
    fn place(&self, rank: usize) -> Place {
        let first = usize::from(self.stored[rank]);
        Place {
            container: self.containers_at + usize::from(self.containers[rank]),
            k: usize::from(self.stored[rank + 1]) - first,
            low: 2 * self.lows_at + first,
            high: 8 * self.highs_at + self.bits[rank] as usize,
            width: usize::from(self.widths[rank]),
        }
    }

    /// Makes chunk `number` the current one. `simd` promises the features of [`avx2`].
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
        self.sums(b, body + n.min(32), n, sb, simd);
        // The low halves follow the containers, the high halves follow the low ones.
        self.containers_at = word(b, at + 7) as usize;
        self.lows_at = self.containers_at + usize::from(self.containers[n]);
        self.highs_at = self.lows_at + usize::from(self.stored[n]).div_ceil(2);
    }

    /// Fills the tables up to rank `n` from the `n` maxima at `b[at]` and the `n` counts
    /// after them. Items after `n` may get arbitrary numbers.
    #[inline(always)]
    fn sums(&mut self, b: &[u8], at: usize, n: usize, sb: usize, simd: bool) {
        #[cfg(target_arch = "x86_64")]
        if simd {
            // SAFETY: the caller promises the features.
            return unsafe { avx2::sums(self, b, at, n, sb) };
        }
        let _ = simd;
        let (maxima, counts) = b[at..at + 2 * n].split_at(n);
        self.maxima[..n].copy_from_slice(maxima);
        for (i, (&max, &count)) in maxima.iter().zip(counts).enumerate() {
            let (k, width) = (stored_values(count) as u16, high_width(max) as u8);
            self.widths[i] = width;
            self.containers[i + 1] = self.containers[i] + (u16::from(count) + 1).min(sb as u16 / 8);
            self.stored[i + 1] = self.stored[i] + k;
            self.bits[i + 1] = self.bits[i] + u32::from(k) * u32::from(width);
        }
    }
}

/// Adds the values of one superblock with 2 or more documents, one at a time.
fn add_scalar(docs: &[u8], p: &Place, sb: usize, w: u16, acc: &mut Scores) {
    let value = |i: usize| {
        let low = bits(docs, 4 * (p.low + i), 4);
        let high = bits(docs, p.high + i * p.width, p.width);
        (low | high << 4) as u16
    };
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

pub struct State {
    /// True only if the CPU has the features that [`avx2`] needs.
    simd: bool,
    chunk: Chunk,
    /// State of the `sb_containers_simd` reader, which does the maxima.
    maxima: sb_containers_simd::State,
}

impl Timed for Reader {
    type State = State;
    const NAME: &'static str = "sb_containers_nibbles_implied";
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
        let sb = g.sb as usize;
        if s.chunk.number != j / 256 {
            s.chunk.enter::<C>(t, j / 256, sb, s.simd, tally);
        }
        // Empty superblocks stop here.
        if !s.chunk.has(j) {
            return;
        }
        let rank = s.chunk.rank(j);
        let place = s.chunk.place(rank);
        if C {
            // The value of a single document was counted with the chunk's maxima.
            tally.positions += place.k.max(1) as u64;
            tally.impacts += place.k as u64;
        }
        if place.k == 0 {
            // One document: one offset byte (sb / 8 is at least 4), and its value is the
            // superblock's maximum.
            let x = usize::from(t.docs[place.container]);
            bump(&mut acc[x % 128], w, u16::from(s.chunk.maxima[rank]));
            return;
        }
        #[cfg(target_arch = "x86_64")]
        if s.simd {
            // SAFETY: `simd` is true only if the CPU has the features.
            return unsafe { avx2::add_values(&t.docs, &place, sb, w, acc) };
        }
        add_scalar(&t.docs, &place, sb, w, acc);
    }
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    use std::arch::x86_64::*;

    use super::{Chunk, Place};
    use crate::access::timed::{Scores, bump, load};

    pub fn available() -> bool {
        is_x86_feature_detected!("avx2")
            && is_x86_feature_detected!("bmi2")
            && is_x86_feature_detected!("popcnt")
    }

    /// For each bitmap byte, the `pshufb` pattern that moves the next values to the slots of
    /// its set bits: slot `i` takes value number (set bits below `i`). A clear bit has 0x80,
    /// which gives a zero. (Copy of the table in `sb_containers_simd`.)
    static SLOTS: [u64; 256] = slots();

    const fn slots() -> [u64; 256] {
        let mut table = [0; 256];
        let mut byte = 0;
        while byte < 256 {
            let (mut slot, mut next) = (0, 0u64);
            while slot < 8 {
                let from = if byte >> slot & 1 == 1 { next } else { 0x80 };
                next += (byte >> slot & 1) as u64;
                table[byte] |= from << (8 * slot);
                slot += 1;
            }
            byte += 1;
        }
        table
    }

    /// Adds `w` times the values that start at `b[0]` to the slots whose bits are set in
    /// `bitmap` (2 bytes per 16 slots). At least 8 bytes must follow the values. (Copy of
    /// `expand` in `sb_containers_simd`.)
    #[inline]
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    fn expand(out: &mut [[u16; 16]], bitmap: &[u8], b: &[u8], w: u16) {
        let mut at = 0;
        let w = _mm256_set1_epi16(w as i16);
        // The values of `hi` are in the upper 8 bytes of the register: add 8 to its patterns
        // (0x80 becomes 0x88, which still gives a zero).
        let upper = _mm_set_epi64x(0x0808_0808_0808_0808, 0);
        for (out, &[lo, hi]) in out.iter_mut().zip(bitmap.as_chunks::<2>().0) {
            let middle = at + lo.count_ones() as usize;
            let values = _mm_set_epi64x(load(b, middle) as i64, load(b, at) as i64);
            at = middle + hi.count_ones() as usize;
            let pattern =
                _mm_set_epi64x(SLOTS[usize::from(hi)] as i64, SLOTS[usize::from(lo)] as i64);
            let pattern = _mm_or_si128(pattern, upper);
            let placed = _mm256_cvtepu8_epi16(_mm_shuffle_epi8(values, pattern));
            let add = _mm256_mullo_epi16(placed, w);
            let out: *mut __m256i = out.as_mut_ptr().cast();
            // SAFETY: `out` points to 16 u16, which are 32 bytes; no alignment is needed.
            unsafe { _mm256_storeu_si256(out, _mm256_adds_epu16(_mm256_loadu_si256(out), add)) };
        }
    }

    /// The 16 half-bytes from half-byte `at` on, one per byte.
    #[inline]
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    fn low_halves(docs: &[u8], at: usize) -> __m128i {
        // An odd start needs 8.5 bytes. The two loads overlap and agree where they do.
        let shift = 4 * (at % 2);
        let x = load(docs, at / 2) >> shift | load(docs, at / 2 + 1) << (8 - shift);
        let x = _mm_cvtsi64_si128(x as i64);
        let mask = _mm_set1_epi8(15);
        let even = _mm_and_si128(x, mask);
        let odd = _mm_and_si128(_mm_srli_epi16::<4>(x), mask);
        _mm_unpacklo_epi8(even, odd)
    }

    /// The 8 high halves from bit `bit` on, each already in the upper half of its byte.
    /// `mask` has a one for every bit to fill.
    #[inline]
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    fn high_halves(docs: &[u8], bit: usize, mask: u64) -> i64 {
        // 8 of them take at most 32 bits, and a load has at least 57 after the shift.
        _pdep_u64(load(docs, bit / 8) >> (bit % 8), mask) as i64
    }

    /// Adds the values of one superblock with 2 or more documents. The loads stay inside the
    /// level and its 16 bytes of padding: each round of 16 starts at a stored value of the
    /// superblock, and its furthest load starts at most 4 bytes later and takes 8 bytes.
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    pub fn add_values(docs: &[u8], p: &Place, sb: usize, w: u16, acc: &mut Scores) {
        // Up to 128 values, and room for the 8-byte loads of `expand`.
        let mut values = [0u8; 128 + 16];
        let rounds = p.k.div_ceil(16);
        let mask = 0x1010_1010_1010_1010 * ((1u64 << p.width) - 1);
        let (mut low, mut high) = (p.low, p.high);
        for out in &mut values.as_chunks_mut::<16>().0[..rounds] {
            let highs = _mm_set_epi64x(
                high_halves(docs, high + 8 * p.width, mask),
                high_halves(docs, high, mask),
            );
            let joined = _mm_or_si128(low_halves(docs, low), highs);
            // SAFETY: `out` is 16 bytes; no alignment is needed.
            unsafe { _mm_storeu_si128(out.as_mut_ptr().cast(), joined) };
            low += 16;
            high += 16 * p.width;
        }
        if p.k < sb / 8 {
            for (&x, &v) in docs[p.container..p.container + p.k].iter().zip(&values) {
                bump(&mut acc[usize::from(x) % 128], w, u16::from(v));
            }
        } else {
            let bitmap = &docs[p.container..p.container + sb / 8];
            expand(acc[..sb].as_chunks_mut().0, bitmap, &values, w);
        }
    }

    #[inline]
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    fn store(out: &mut [u16], x: __m128i) {
        let out: &mut [u16; 8] = out.try_into().unwrap();
        // SAFETY: `out` is 16 bytes; no alignment is needed.
        unsafe { _mm_storeu_si128(out.as_mut_ptr().cast(), x) };
    }

    /// `Chunk::sums`, 8 superblocks at a time. The loads run at most 7 bytes past the
    /// counts, into the next chunk or the padding.
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    pub fn sums(c: &mut Chunk, b: &[u8], at: usize, n: usize, sb: usize) {
        // Largest container.
        let limit = _mm_set1_epi16(sb as i16 / 8);
        let last_item = _mm256_set1_epi16(0x0f0e);
        // Low half of the vectors: stored values. High half: container bytes.
        let mut before = _mm256_setzero_si256();
        // Bits needed for each number from 0 to 15.
        let width_of = _mm_setr_epi8(0, 1, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 4, 4, 4, 4);
        let mut bits_before = _mm256_setzero_si256();
        for i in (0..n).step_by(8) {
            let counts = _mm_cvtepu8_epi16(_mm_cvtsi64_si128(load(b, at + n + i) as i64));
            let docs = _mm_add_epi16(counts, _mm_set1_epi16(1));
            // One document (a count byte of 0) stores no value.
            let one = _mm_cmpeq_epi16(counts, _mm_setzero_si128());
            let stored = _mm_andnot_si128(one, docs);
            let x = _mm256_set_m128i(_mm_min_epu16(docs, limit), stored);
            // Running sums of the 8 items: add the vector moved by 1, 2 and 4 items.
            let x = _mm256_add_epi16(x, _mm256_slli_si256::<2>(x));
            let x = _mm256_add_epi16(x, _mm256_slli_si256::<4>(x));
            let x = _mm256_add_epi16(x, _mm256_slli_si256::<8>(x));
            let x = _mm256_add_epi16(x, before);
            before = _mm256_shuffle_epi8(x, last_item);
            store(&mut c.stored[i + 1..i + 9], _mm256_castsi256_si128(x));
            store(
                &mut c.containers[i + 1..i + 9],
                _mm256_extracti128_si256::<1>(x),
            );

            let maxima = load(b, at + i);
            c.maxima[i..i + 8].copy_from_slice(&maxima.to_le_bytes());
            let maxima = _mm_cvtsi64_si128(maxima as i64);
            let high = _mm_and_si128(_mm_srli_epi16::<4>(maxima), _mm_set1_epi8(15));
            let widths = _mm_shuffle_epi8(width_of, high);
            c.widths[i..i + 8].copy_from_slice(&_mm_cvtsi128_si64(widths).to_le_bytes());
            // The sums of 8 items fit in 16 bits, those of the chunk do not.
            let y = _mm_mullo_epi16(stored, _mm_cvtepu8_epi16(widths));
            let y = _mm_add_epi16(y, _mm_slli_si128::<2>(y));
            let y = _mm_add_epi16(y, _mm_slli_si128::<4>(y));
            let y = _mm_add_epi16(y, _mm_slli_si128::<8>(y));
            let y = _mm256_add_epi32(_mm256_cvtepu16_epi32(y), bits_before);
            bits_before = _mm256_permutevar8x32_epi32(y, _mm256_set1_epi32(7));
            let out: &mut [u32; 8] = (&mut c.bits[i + 1..i + 9]).try_into().unwrap();
            // SAFETY: `out` is 32 bytes; no alignment is needed.
            unsafe { _mm256_storeu_si256(out.as_mut_ptr().cast(), y) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::timed::replay;
    use crate::access::{Occupied, Term};
    use crate::bs1::formats::sb_containers_nibbles_implied::tests::edge_lists;
    use crate::bs1::superblock_maxima;

    #[test]
    fn costs_by_hand() {
        let g = Geometry { docs: 1024, sb: 64 };
        let list = [(5, 3), (70, 9), (71, 20), (600, 200)];
        let index = Occupied::new(g, &list);
        let mut t = Term::new(g, &Reader, &list, &index);
        // Chunk count, one entry, 3 numbers, 3 maxima.
        assert_eq!(t.maxima().bytes, 2 + 11 + 3 + 3);
        let c = t.query(&[0, 1, 9]).cursor;
        // The same and 3 counts; containers of 1, 2 and 1 bytes; 2 low halves; 2 high bits.
        assert_eq!((c.bytes, c.regions), (2 + 11 + 3 + 3 + 3 + 4 + 1 + 1, 2));
        // The chunk's 3 numbers and maxima; 4 documents, of which 2 have a stored value.
        assert_eq!((c.items.positions, c.items.impacts), (3 + 4, 3 + 2));
        assert_eq!(c.items.directory, 1 + 3);
    }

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

    /// Checks the tables of both paths against each other, and that every load of
    /// `add_values` ends inside the level plus its padding.
    fn check_places(g: Geometry, t: &Stored) {
        let sb = g.sb as usize;
        let mut chunks = [Chunk::new(), Chunk::new()];
        let fast = Reader::state(g).simd;
        for number in 0..(g.superblocks() as u32).div_ceil(256) {
            for (c, simd) in chunks.iter_mut().zip([false, fast]) {
                c.enter::<false>(t, number, sb, simd, &mut Tally::default());
            }
            let [a, b] = &chunks;
            assert_eq!(a.occupied, b.occupied);
            let n: u32 = a.occupied.iter().map(|o| o.count_ones()).sum();
            if n == 0 {
                continue;
            }
            let n = n as usize;
            assert_eq!(a.containers[..=n], b.containers[..=n]);
            assert_eq!(a.stored[..=n], b.stored[..=n]);
            assert_eq!(a.bits[..=n], b.bits[..=n]);
            assert_eq!(a.widths[..n], b.widths[..n]);
            assert_eq!(a.maxima[..n], b.maxima[..n]);
            for p in (0..n).map(|rank| a.place(rank)).filter(|p| p.k > 0) {
                let last = 16 * (p.k.div_ceil(16) - 1);
                let low = (p.low + last) / 2 + 1;
                let high = (p.high + (last + 8) * p.width) / 8;
                assert!(low.max(high) + 8 <= t.docs.len());
            }
        }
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
            let bytes = Stored::new(t.encoded());
            check_places(g, &bytes);
            stored.push(bytes);
        }
        let terms: Vec<_> = stored.iter().zip(lists.iter().map(|l| l.1)).collect();
        let want = (ub, scores, tally);
        assert!(run(g, &terms, false) == want, "scalar path, sb {}", g.sb);
        assert!(run(g, &terms, true) == want, "fast path, sb {}", g.sb);
    }

    #[test]
    fn all_readers_on_edge_cases() {
        #[cfg(target_arch = "x86_64")]
        if !avx2::available() {
            eprintln!("SKIPPED the fast path: no AVX2 or BMI2");
        }
        for sb in [32, 64, 128] {
            let (docs, lists) = edge_lists(sb);
            for list in lists {
                check(Geometry { docs, sb }, &[(list, 1)]);
            }
        }
    }

    fn value(d: u32) -> u8 {
        (d.wrapping_mul(2_654_435_761) >> 24) as u8 % 255 + 1
    }

    #[test]
    fn full_empty_and_saturating_terms() {
        for sb in [32, 64, 128] {
            // Full chunks have the largest sums; the last superblock is cut short.
            let docs = 2 * 256 * sb + 40 * sb + 3;
            let g = Geometry { docs, sb };
            let list = |step| (0..docs).step_by(step).map(|d| (d, value(d))).collect();
            let high = (0..docs).map(|d| (d, 255 - (d % 7) as u8)).collect();
            check(g, &[(vec![], 5), (high, 1)]);
            check(g, &[(list(1), 200), (list(3), 250), (list(2), 257)]);
            // About one document per superblock, times a weight that saturates.
            let step = sb as usize - 3;
            check(g, &[(list(step), 257), (list(step + 9), 255)]);
        }
    }

    /// Every number of documents, every width and every place of the first bit.
    #[test]
    fn every_count_and_width() {
        for sb in [32, 64, 128] {
            let mut p = Vec::new();
            for j in 0..5 * sb {
                let (k, max) = (j / 5 + 1, [9, 31, 63, 127, 255][j as usize % 5]);
                // Spread over the superblock: 5 is odd, so all the slots differ.
                let mut own: Vec<u32> = (0..k).map(|i| (5 * i + j) % sb).collect();
                own.sort_unstable();
                p.extend(own.iter().map(|x| {
                    let d = j * sb + x;
                    let v = if *x == own[0] {
                        max
                    } else {
                        value(d) % max + 1
                    };
                    (d, v)
                }));
            }
            let docs = 5 * sb * sb;
            check(Geometry { docs, sb }, &[(p, 3)]);
        }
    }
}
