//! Readers of `sb_containers_simd`: the bytes and the steps of `sb_containers`, with AVX2.
//!
//! Three loops of the timed reader are vectorised: the maxima of chunks with a bitmap, the
//! values of superblocks with a bitmap, and the sums that turn a chunk's counts into
//! offsets. Position lists and the search for a chunk entry are scalar, as before.
//! Without AVX2 the frozen `sb_containers` reader does the work.

use super::sb_containers::{ChunkState, Reader as Scalar};
use crate::access::probe::Probe;
use crate::access::timed::{Scores, Stored, Tally, Timed};
use crate::access::{Cursor, Geometry, Layout};
use crate::bs1::{Bs1Format, Posting, formats};

pub struct Reader;

/// The bytes are those of `sb_containers`, so the counts are too.
impl Layout for Reader {
    fn format(&self) -> &'static dyn Bs1Format {
        &formats::sb_containers_simd::SbContainersSimd
    }
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
        Scalar.read_maxima(g, p)
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        Scalar.cursor(g)
    }
}

// ---------------- the timed reader: the same steps without logging ----------------

pub struct State {
    /// `Some` exactly when the CPU has the features that [`avx2`] needs.
    #[cfg(target_arch = "x86_64")]
    simd: Option<avx2::Chunk>,
    scalar: ChunkState,
}

impl Timed for Reader {
    type State = State;
    const NAME: &'static str = "sb_containers_simd";
    fn state(g: Geometry) -> State {
        State {
            #[cfg(target_arch = "x86_64")]
            simd: avx2::available().then(avx2::Chunk::new),
            scalar: Scalar::state(g),
        }
    }
    fn reset(s: &mut State) {
        #[cfg(target_arch = "x86_64")]
        if let Some(chunk) = &mut s.simd {
            chunk.reset();
        }
        Scalar::reset(&mut s.scalar);
    }
    fn maxima<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut State,
        w: u16,
        ub: &mut [u16],
        n: &mut Tally,
    ) {
        #[cfg(target_arch = "x86_64")]
        if s.simd.is_some() {
            // SAFETY: `simd` is `Some` only if the CPU has the features.
            return unsafe { avx2::maxima::<C>(t, w, ub, n) };
        }
        Scalar::maxima::<C>(t, g, &mut s.scalar, w, ub, n);
    }
    #[inline]
    fn read<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut State,
        j: u32,
        w: u16,
        acc: &mut Scores,
        n: &mut Tally,
    ) {
        #[cfg(target_arch = "x86_64")]
        if let Some(chunk) = &mut s.simd {
            let sb = g.sb as usize;
            if chunk.number != j / 256 {
                // SAFETY: as in `maxima`.
                unsafe { chunk.load::<C>(t, j / 256, sb, n) };
            }
            // Empty superblocks stop here, before any call.
            if chunk.has(j) {
                // SAFETY: as in `maxima`.
                unsafe { chunk.add_values::<C>(t, sb, j, w, acc, n) };
            }
            return;
        }
        Scalar::read::<C>(t, g, &mut s.scalar, j, w, acc, n);
    }
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    use std::arch::x86_64::*;
    use std::cmp::Ordering;

    use crate::access::timed::{PAD, Scores, Stored, Tally, bump, load};
    use crate::bs1::formats::bic_pfor32_sbd_dir::word;

    const ENTRY: usize = 11;

    pub fn available() -> bool {
        is_x86_feature_detected!("avx2") && is_x86_feature_detected!("popcnt")
    }

    /// For each bitmap byte, the `pshufb` pattern that moves the next values to the slots of
    /// its set bits: slot `i` takes value number (set bits below `i`). A clear bit has 0x80,
    /// which gives a zero. The pattern of slot `i` is byte `i` of the word.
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

    /// Adds `w` times the values that start at `b[at]` to the slots whose bits are set in
    /// `bitmap` (2 bytes per 16 slots), with the arithmetic of `bump`. There is no branch on
    /// the bits. Each load starts at most at the end of the values, and at least 8 bytes
    /// follow them: the chunk's counts, or the padding.
    #[inline]
    #[target_feature(enable = "avx2,popcnt")]
    pub fn expand(out: &mut [[u16; 16]], bitmap: &[u8], b: &[u8], mut at: usize, w: u16) {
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

    /// The whole pass over a term's maxima.
    #[target_feature(enable = "avx2,popcnt")]
    pub fn maxima<const C: bool>(t: &Stored, w: u16, ub: &mut [u16], tally: &mut Tally) {
        let b = &t.sbs[..];
        if b.len() == PAD {
            return;
        }
        let entries = usize::from(u16::from_le_bytes([b[0], b[1]]));
        for e in b[2..2 + ENTRY * entries].as_chunks::<ENTRY>().0 {
            let first = 256 * usize::from(u16::from_le_bytes([e[0], e[1]]));
            let n = usize::from(e[2]) + 1;
            let body = word(e, 3) as usize;
            let out = &mut ub[first..];
            if C {
                tally.positions += n as u64;
                tally.impacts += n as u64;
            }
            if n < 32 {
                for (&l, &m) in b[body..body + n].iter().zip(&b[body + n..body + 2 * n]) {
                    bump(&mut out[usize::from(l)], w, u16::from(m));
                }
                continue;
            }
            let bitmap = &b[body..body + 32];
            if let Some(out) = out.first_chunk_mut::<256>() {
                expand(out.as_chunks_mut().0, bitmap, b, body + 32, w);
            } else {
                // The collection ends inside this chunk: go through a full-size array.
                let mut full = [0u16; 256];
                expand(full.as_chunks_mut().0, bitmap, b, body + 32, w);
                for (o, x) in out.iter_mut().zip(full) {
                    *o = o.saturating_add(x);
                }
            }
        }
    }

    /// What a term keeps between reads: where everything of the current chunk is.
    pub struct Chunk {
        entries: usize,
        /// Chunk number the fields below describe.
        pub number: u32,
        /// All zero if the term does not have the chunk.
        occupied: [u64; 4],
        ranks: [u16; 4],
        /// Start of the chunk's containers and of its values in the document level.
        containers_at: usize,
        values_at: usize,
        /// Bytes of containers, and values, before each rank. A chunk has at most
        /// 256 * 128 = 32,768 values, so 16 bits are enough.
        containers: [u16; 257],
        values: [u16; 257],
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn store(out: &mut [u16], x: __m128i) {
        let out: &mut [u16; 8] = out.try_into().unwrap();
        // SAFETY: `out` is 16 bytes; no alignment is needed.
        unsafe { _mm_storeu_si128(out.as_mut_ptr().cast(), x) };
    }

    impl Chunk {
        pub fn new() -> Self {
            Self {
                entries: usize::MAX,
                number: u32::MAX,
                occupied: [0; 4],
                ranks: [0; 4],
                containers_at: 0,
                values_at: 0,
                containers: [0; 257],
                values: [0; 257],
            }
        }

        pub fn reset(&mut self) {
            self.entries = usize::MAX;
            self.number = u32::MAX;
        }

        /// Whether the term has postings in superblock `j` of the current chunk.
        #[inline(always)]
        pub fn has(&self, j: u32) -> bool {
            self.occupied[j as usize % 256 / 64] >> (j % 64) & 1 == 1
        }

        #[target_feature(enable = "avx2,popcnt")]
        pub fn load<const C: bool>(
            &mut self,
            t: &Stored,
            number: u32,
            sb: usize,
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
                    Ordering::Less => lo = mid + 1,
                    Ordering::Greater => hi = mid,
                    Ordering::Equal => break at,
                }
            };
            let n = usize::from(b[at + 2]) + 1;
            if C {
                tally.positions += n as u64;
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
            // The counts follow the numbers and the n maxima.
            self.sum_counts(b, body + n.min(32) + n, n, sb);
            self.containers_at = word(b, at + 7) as usize;
            self.values_at = self.containers_at + usize::from(self.containers[n]);
        }

        /// Fills `containers` and `values` up to rank `n` from the `n` counts at `b[at]`.
        /// Works on 8 counts at a time: the low half of each vector sums the documents and
        /// the high half the container bytes. Items after `n` get arbitrary numbers.
        #[inline]
        #[target_feature(enable = "avx2,popcnt")]
        fn sum_counts(&mut self, b: &[u8], at: usize, n: usize, sb: usize) {
            // A container has min(documents, sb / 8) bytes; the low half has no limit.
            let limit = _mm256_set_m128i(_mm_set1_epi16(sb as i16 / 8), _mm_set1_epi16(i16::MAX));
            let last_item = _mm256_set1_epi16(0x0f0e);
            let mut before = _mm256_setzero_si256();
            for i in (0..n).step_by(8) {
                let counts = _mm_cvtepu8_epi16(_mm_cvtsi64_si128(load(b, at + i) as i64));
                let docs = _mm_add_epi16(counts, _mm_set1_epi16(1));
                let x = _mm256_min_epu16(_mm256_broadcastsi128_si256(docs), limit);
                // Running sums of the 8 items: add the vector moved by 1, 2 and 4 items.
                let x = _mm256_add_epi16(x, _mm256_slli_si256::<2>(x));
                let x = _mm256_add_epi16(x, _mm256_slli_si256::<4>(x));
                let x = _mm256_add_epi16(x, _mm256_slli_si256::<8>(x));
                let x = _mm256_add_epi16(x, before);
                before = _mm256_shuffle_epi8(x, last_item);
                store(&mut self.values[i + 1..i + 9], _mm256_castsi256_si128(x));
                store(
                    &mut self.containers[i + 1..i + 9],
                    _mm256_extracti128_si256::<1>(x),
                );
            }
        }

        /// Adds the values of superblock `j`, which must be occupied (see [`Self::has`]).
        #[target_feature(enable = "avx2,popcnt")]
        pub fn add_values<const C: bool>(
            &self,
            t: &Stored,
            sb: usize,
            j: u32,
            w: u16,
            acc: &mut Scores,
            tally: &mut Tally,
        ) {
            let (i, bit) = (j as usize % 256 / 64, j % 64);
            let below = self.occupied[i] & ((1 << bit) - 1);
            let rank = usize::from(self.ranks[i]) + below.count_ones() as usize;
            let at = self.containers_at + usize::from(self.containers[rank]);
            let v = self.values_at + usize::from(self.values[rank]);
            let k = usize::from(self.values[rank + 1] - self.values[rank]);
            if C {
                tally.positions += k as u64;
                tally.impacts += k as u64;
            }
            let docs = &t.docs[..];
            if k < sb / 8 {
                for (&x, &v) in docs[at..at + k].iter().zip(&docs[v..v + k]) {
                    bump(&mut acc[usize::from(x) % 128], w, u16::from(v));
                }
            } else {
                let bitmap = &docs[at..at + sb / 8];
                expand(acc[..sb].as_chunks_mut().0, bitmap, docs, v, w);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::timed::{bump, replay};
    use crate::bs1::superblock_maxima;

    /// Bounds, scores of every superblock and tally of one replay over all superblocks.
    fn run<L: Timed>(g: Geometry, terms: &[(&Stored, u16)]) -> (Vec<u16>, Vec<u16>, Tally) {
        let all: Vec<u32> = (0..g.superblocks() as u32).collect();
        let mut states: Vec<_> = terms.iter().map(|_| L::state(g)).collect();
        let (mut ub, mut scores, mut n) = (vec![0; all.len()], Vec::new(), Tally::default());
        replay::<L, true>(g, terms, &all, &mut states, &mut ub, &mut n, |acc| {
            scores.extend_from_slice(&acc[..g.sb as usize]);
        });
        (ub, scores, n)
    }

    /// Checks the reader against the postings and against the scalar reader.
    fn check(g: Geometry, lists: &[(Vec<Posting>, u16)]) {
        let mut ub = vec![0; g.superblocks()];
        let mut scores = vec![0; g.superblocks() * g.sb as usize];
        let mut stored = Vec::new();
        for (list, w) in lists {
            for (j, m) in superblock_maxima(list, g.sb) {
                bump(&mut ub[j as usize], *w, u16::from(m));
            }
            for &(d, v) in list {
                bump(&mut scores[d as usize], *w, u16::from(v));
            }
            stored.push(Stored::new(&Reader.format().encode(g.docs, g.sb, list)));
        }
        let terms: Vec<_> = stored.iter().zip(lists.iter().map(|l| l.1)).collect();
        let got = run::<Reader>(g, &terms);
        assert_eq!((&got.0, &got.1), (&ub, &scores));
        assert_eq!(got, run::<Scalar>(g, &terms));
    }

    fn value(d: u32) -> u8 {
        (d.wrapping_mul(2_654_435_761) >> 24) as u8 % 255 + 1
    }

    #[test]
    #[cfg(target_arch = "x86_64")]
    fn shuffles_equal_scalar_for_every_byte() {
        if !avx2::available() {
            eprintln!("SKIPPED: no AVX2");
            return;
        }
        let values: Vec<u8> = (0..32).map(|i| 255 - 7 * i as u8).collect();
        for byte in 0..=255u8 {
            for bitmap in [[byte, 0], [0, byte], [byte, 0xff], [byte, !byte]] {
                // The last pairs saturate; 300 also makes the multiplication wrap.
                for (start, w) in [(0, 1), (9, 32), (5, 300), (65_000, 3), (65_535, 1)] {
                    let mut want = [start; 16];
                    let mut next = values[3..].iter();
                    for (i, slot) in want.iter_mut().enumerate() {
                        if bitmap[i / 8] >> (i % 8) & 1 == 1 {
                            bump(slot, w, u16::from(*next.next().unwrap()));
                        }
                    }
                    let mut got = [[start; 16]];
                    // SAFETY: the features were checked above.
                    unsafe { avx2::expand(&mut got, &bitmap, &values, 3, w) };
                    assert_eq!(got[0], want, "{bitmap:?} {start} {w}");
                }
            }
        }
    }

    #[test]
    fn chunk_sizes_and_short_last_chunk() {
        for sb in [32, 64, 128] {
            // Superblocks in the last chunk, and the documents missing from the last one.
            for (last, missing) in [(1, 0), (31, 0), (32, 5), (33, 0), (100, 7), (256, 1)] {
                let docs = (4 * 256 + last) * sb - missing;
                let mut p = Vec::new();
                // Chunk 3 stays empty.
                for (chunk, n) in [(0, 31), (1, 32), (2, 256), (4, last)] {
                    for i in 0..n {
                        let local = if n < 33 && chunk < 4 { 8 * i + 7 } else { i };
                        let first = (256 * chunk + local) * sb;
                        // From 1 document to a full superblock, so both kinds of container.
                        let step = 1 + i % sb;
                        let own = (first..first + sb).step_by(step as usize);
                        p.extend(own.filter(|&d| d < docs).map(|d| (d, value(d))));
                    }
                }
                check(Geometry { docs, sb }, &[(p, 7)]);
            }
        }
    }

    #[test]
    fn full_term_and_empty_term() {
        for sb in [32, 64, 128] {
            // All 256 * sb documents of a chunk: the largest sums.
            let docs = 2 * 256 * sb + 3;
            let full = (0..docs).map(|d| (d, value(d))).collect();
            check(Geometry { docs, sb }, &[(vec![], 5), (full, 1)]);
        }
    }

    #[test]
    fn sums_saturate() {
        for sb in [32, 64, 128] {
            let docs = 256 * sb + 40 * sb;
            let list = |step| (0..docs).step_by(step).map(|d| (d, value(d))).collect();
            let g = Geometry { docs, sb };
            check(g, &[(list(1), 200), (list(3), 250), (list(2), 257)]);
        }
    }
}
