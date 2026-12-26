//! Readers of `t56_bitmap_sizes`: as `t56_bitmap`, but a group's place is not stored. It is
//! the base of its chunk of 32 occupied groups plus the lengths of the groups before it in the
//! chunk, which follow from their kind bytes. Reading every group in order needs no sums.

use crate::access::probe::{Level, Probe};
use crate::access::timed::{Scores, Stored, Tally, Timed, add_dense, bump, load};
use crate::access::{Cursor, Geometry, Layout};
use crate::bs1::formats::bic_pfor32_sbd_dir::word;
use crate::bs1::formats::t56_bitmap::decode_group;
use crate::bs1::formats::t56_bitmap_sizes::group_words;
use crate::bs1::{Bs1Format, Posting, formats};
use crate::simdbp::Kernel;
use Level::{Documents, Superblocks};

const GROUP: usize = 256;

/// The cursor keeps the last decoded group and the section starts.
pub struct Reader;

/// The bitmap follows the 16-byte header. The number of occupied groups is its second field.
const BITMAP: usize = 16;
const COUNT_AT: usize = 4;
/// Bitmap words per stored rank.
const SPAN: usize = 8;
/// Occupied groups per stored base.
const CHUNK: usize = 32;

/// Where the sections of a level with `count > 0` occupied groups start.
#[derive(Clone, Copy, Default)]
struct Sections {
    ranks: usize,
    bases: usize,
    kinds: usize,
    /// Odd when `count` is odd, so the payload cannot be read as `u16` words in place.
    payload: usize,
}

impl Sections {
    #[inline(always)]
    fn new(slots: usize, count: usize) -> Self {
        let words = slots.div_ceil(GROUP * 64);
        let ranks = BITMAP + 8 * words;
        let bases = ranks + 4 * words.div_ceil(SPAN);
        let kinds = bases + 4 * count.div_ceil(CHUNK);
        Self {
            ranks,
            bases,
            kinds,
            payload: kinds + count,
        }
    }
}

/// Decodes the group whose payload starts at `at`, and counts its numbers.
fn read_group(
    p: &mut Probe,
    level: Level,
    at: usize,
    kind: u8,
    origin: u32,
    out: &mut Vec<Posting>,
) {
    let data = p.get(level, at..at + 2 * group_words(kind));
    if kind > 8 {
        p.items.positions += u64::from(kind - 8);
        p.items.impacts += u64::from(kind - 8);
    } else {
        p.items.impacts += GROUP as u64;
    }
    decode_group(data, kind, origin, Kernel::best(16), out);
}

struct SizesCursor {
    g: Geometry,
    /// Unknown before the first read; then `None` inside if the term has no postings.
    sections: Option<Option<Sections>>,
    group: Option<usize>,
    postings: Vec<Posting>,
}

impl SizesCursor {
    fn load(&mut self, p: &mut Probe, group: usize) {
        self.postings.clear();
        let slots = self.g.docs as usize;
        let sections = *self.sections.get_or_insert_with(|| {
            let count = p.u32(Documents, COUNT_AT) as usize;
            (count > 0).then(|| Sections::new(slots, count))
        });
        // As in `t56_bitmap`, finding a group counts as one directory item ...
        p.items.directory += 1;
        let Some(s) = sections else {
            return;
        };
        let (i, bit) = (group / 64, group % 64);
        let bits = |b: &[u8]| u64::from_le_bytes(b.try_into().unwrap());
        let own = bits(p.get(Documents, BITMAP + 8 * i..BITMAP + 8 * i + 8));
        if own >> bit & 1 == 0 {
            return;
        }
        let first = i / SPAN * SPAN;
        let stored = p.u32(Documents, s.ranks + 4 * (i / SPAN));
        let before = p.get(Documents, BITMAP + 8 * first..BITMAP + 8 * i);
        let before: u32 = before.chunks(8).map(|b| bits(b).count_ones()).sum();
        let below = (own & ((1 << bit) - 1)).count_ones();
        let rank = (stored + before + below) as usize;

        let base = p.u32(Documents, s.bases + 4 * (rank / CHUNK)) as usize;
        let chunk = s.kinds + rank / CHUNK * CHUNK;
        let kinds = p.get(Documents, chunk..s.kinds + rank + 1);
        let (&kind, earlier) = kinds.split_last().unwrap();
        // ... and here every earlier group whose length is added up is one more.
        p.items.directory += earlier.len() as u64;
        let sum: usize = earlier.iter().map(|&k| group_words(k)).sum();
        let at = s.payload + 2 * (base + sum);
        let origin = (group * GROUP) as u32;
        read_group(p, Documents, at, kind, origin, &mut self.postings);
    }
}

impl Cursor for SizesCursor {
    fn read(&mut self, p: &mut Probe, j: u32, out: &mut Vec<Posting>) {
        let (start, end) = self.g.span(j);
        let group = start as usize / GROUP;
        if self.group != Some(group) {
            self.group = Some(group);
            self.load(p, group);
        }
        let inside = self.postings.iter().filter(|x| x.0 >= start && x.0 < end);
        out.extend(inside);
    }
    fn forget(&mut self) {
        self.group = None;
        self.sections = None;
    }
}

impl Layout for Reader {
    fn format(&self) -> &'static dyn Bs1Format {
        &formats::t56_bitmap_sizes::T56BitmapSizes
    }
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
        let mut out = Vec::new();
        p.items.directory += g.superblocks().div_ceil(GROUP) as u64;
        let count = p.u32(Superblocks, COUNT_AT) as usize;
        if count == 0 {
            return out;
        }
        let s = Sections::new(g.superblocks(), count);
        let bitmap = p.get(Superblocks, BITMAP..s.ranks);
        let kinds = p.get(Superblocks, s.kinds..s.payload);
        // Set bits come in the order of the kinds and the payload: no ranks, bases or sums.
        let set = (0..8 * bitmap.len()).filter(|&i| bitmap[i / 8] >> (i % 8) & 1 == 1);
        let mut at = s.payload;
        for (i, &kind) in set.zip(kinds) {
            read_group(p, Superblocks, at, kind, (i * GROUP) as u32, &mut out);
            at += 2 * group_words(kind);
        }
        out
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        Box::new(SizesCursor {
            g,
            sections: None,
            group: None,
            postings: Vec::new(),
        })
    }
}

// ---------------- the timed reader: the same steps without logging ----------------

pub struct SizesState {
    kernel: Kernel,
    /// True only if the CPU has AVX2.
    simd: bool,
    /// Occupied groups of the document level; `usize::MAX` until the header is read.
    count: usize,
    /// Document level; valid when `count` is neither 0 nor `usize::MAX`.
    sections: Sections,
    group: usize,
    empty: bool,
    values: [u16; GROUP],
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    use std::arch::x86_64::*;

    pub fn available() -> bool {
        is_x86_feature_detected!("avx2")
    }

    /// The 32 bytes from byte `32 - n` on are `n` times 0xFF, then zeros.
    static KEEP: [u8; 64] = {
        let mut table = [0; 64];
        let mut i = 0;
        while i < 32 {
            table[i] = 0xff;
            i += 1;
        }
        table
    };

    #[inline]
    #[target_feature(enable = "avx2")]
    fn load(bytes: &[u8; 32]) -> __m256i {
        // SAFETY: the reference covers the 32 bytes; no alignment is needed.
        unsafe { _mm256_loadu_si256(bytes.as_ptr().cast()) }
    }

    /// Sum of the lengths, in words, of the first `n < 32` groups of a chunk.
    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn sum_words(kinds: &[u8; 32], n: usize) -> usize {
        let kinds = load(kinds);
        let eight = _mm256_set1_epi8(8);
        let pairs = _mm256_sub_epi8(kinds, eight);
        // 16 * kind. There is no shift of bytes, but after the mask no bit of a byte moves
        // into the next one. Only right for kinds up to 8, the only ones that use it.
        let packed = _mm256_slli_epi16::<4>(_mm256_and_si256(kinds, _mm256_set1_epi8(15)));
        // A kind is at most 64, so the signed comparison is fine.
        let words = _mm256_blendv_epi8(packed, pairs, _mm256_cmpgt_epi8(kinds, eight));
        let keep = load(KEEP[32 - n..].first_chunk().unwrap());
        // Adds up each 8 bytes, as unsigned numbers; then the four sums are added.
        let sums = _mm256_sad_epu8(_mm256_and_si256(words, keep), _mm256_setzero_si256());
        let sums = _mm_add_epi64(
            _mm256_castsi256_si128(sums),
            _mm256_extracti128_si256::<1>(sums),
        );
        (_mm_cvtsi128_si64(sums) + _mm_extract_epi64::<1>(sums)) as usize
    }
}

fn simd_available() -> bool {
    #[cfg(target_arch = "x86_64")]
    return avx2::available();
    #[cfg(not(target_arch = "x86_64"))]
    false
}

/// Sum of the lengths, in words, of the first `n < 32` groups of a chunk. `kinds` may run on
/// past the chunk's last group. `simd` must come from [`simd_available`].
#[inline(always)]
fn sum_words(kinds: &[u8; CHUNK], n: usize, simd: bool) -> usize {
    #[cfg(target_arch = "x86_64")]
    if simd {
        // SAFETY: `simd` is true only if the CPU has AVX2.
        return unsafe { avx2::sum_words(kinds, n) };
    }
    let _ = simd;
    kinds[..n].iter().map(|&k| group_words(k)).sum()
}

/// Kind byte and payload start of occupied group number `rank`.
#[inline(always)]
fn find(b: &[u8], s: &Sections, rank: usize, simd: bool) -> (usize, usize) {
    // The 32 zero bytes at the end of the level keep this load inside.
    let kinds = b[s.kinds + rank / CHUNK * CHUNK..].first_chunk().unwrap();
    let base = word(b, s.bases + 4 * (rank / CHUNK)) as usize;
    let sum = sum_words(kinds, rank % CHUNK, simd);
    (
        usize::from(kinds[rank % CHUNK]),
        s.payload + 2 * (base + sum),
    )
}

/// Rank of group `i`, or `None` if the group is empty.
#[inline(always)]
fn rank_of(b: &[u8], s: &Sections, i: usize) -> Option<usize> {
    let (w, bit) = (i / 64, i % 64);
    let own = load(b, BITMAP + 8 * w);
    if own >> bit & 1 == 0 {
        return None;
    }
    let mut rank = word(b, s.ranks + 4 * (w / SPAN)) + (own & ((1 << bit) - 1)).count_ones();
    for before in w / SPAN * SPAN..w {
        rank += load(b, BITMAP + 8 * before).count_ones();
    }
    Some(rank as usize)
}

/// Unpacks a group of `width` bits. `data` may start at an odd address, so the words are
/// first copied to an aligned array, as the format's own decoder does.
#[inline(always)]
fn unpack(kernel: Kernel, width: usize, data: &[u8], values: &mut [u16; GROUP]) {
    let mut packed = [0u16; 128];
    let words = &mut packed[..16 * width];
    for (dst, &bytes) in words.iter_mut().zip(data.as_chunks::<2>().0) {
        *dst = u16::from_le_bytes(bytes);
    }
    kernel.unpack(16, width, words, values);
}

impl Timed for Reader {
    type State = SizesState;
    const NAME: &'static str = "t56_bitmap_sizes";
    fn state(_: Geometry) -> SizesState {
        SizesState {
            kernel: Kernel::best(16),
            simd: simd_available(),
            count: usize::MAX,
            sections: Sections::default(),
            group: usize::MAX,
            empty: true,
            values: [0; GROUP],
        }
    }
    fn reset(s: &mut SizesState) {
        s.count = usize::MAX;
        s.group = usize::MAX;
    }
    fn maxima<const C: bool>(
        t: &Stored,
        _: Geometry,
        s: &mut SizesState,
        w: u16,
        ub: &mut [u16],
        n: &mut Tally,
    ) {
        let b = &t.sbs[..];
        let count = word(b, COUNT_AT) as usize;
        if count == 0 {
            return;
        }
        let sections = Sections::new(ub.len(), count);
        // The next group's kind byte and payload.
        let (mut kind_at, mut at) = (sections.kinds, sections.payload);
        for i in 0..ub.len().div_ceil(GROUP * 64) {
            let mut set = load(b, BITMAP + 8 * i);
            while set != 0 {
                let group = 64 * i + set.trailing_zeros() as usize;
                set &= set - 1;
                let kind = usize::from(b[kind_at]);
                kind_at += 1;
                let data = &b[at..at + 2 * group_words(kind as u8)];
                at += data.len();
                let out = &mut ub[GROUP * group..];
                if kind > 8 {
                    for &[p, v] in data.as_chunks::<2>().0 {
                        bump(&mut out[usize::from(p)], w, u16::from(v));
                    }
                    if C {
                        n.positions += kind as u64 - 8;
                        n.impacts += kind as u64 - 8;
                    }
                } else {
                    unpack(s.kernel, kind, data, &mut s.values);
                    // Stops after 256 values, or earlier at the end of the last group.
                    add_dense(out, &s.values, w);
                    if C {
                        n.impacts += GROUP as u64;
                    }
                }
            }
        }
    }
    #[inline]
    fn read<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut SizesState,
        j: u32,
        w: u16,
        acc: &mut Scores,
        n: &mut Tally,
    ) {
        let start = (j * g.sb) as usize;
        let i = start / GROUP;
        if s.group != i {
            s.group = i;
            s.empty = true;
            let b = &t.docs[..];
            if s.count == usize::MAX {
                s.count = word(b, COUNT_AT) as usize;
                s.sections = Sections::new(g.docs as usize, s.count);
            }
            // A term without postings has no bitmap to look at.
            if s.count == 0 {
                return;
            }
            let Some(rank) = rank_of(b, &s.sections, i) else {
                return;
            };
            s.empty = false;
            let (kind, at) = find(b, &s.sections, rank, s.simd);
            if kind > 8 {
                s.values.fill(0);
                for &[p, v] in b[at..at + 2 * (kind - 8)].as_chunks::<2>().0 {
                    s.values[usize::from(p)] = u16::from(v);
                }
                if C {
                    n.positions += kind as u64 - 8;
                    n.impacts += kind as u64 - 8;
                }
            } else {
                unpack(s.kernel, kind, &b[at..at + 32 * kind], &mut s.values);
                if C {
                    n.impacts += GROUP as u64;
                }
            }
        }
        if !s.empty {
            let sb = g.sb as usize;
            add_dense(&mut acc[..sb], &s.values[start % GROUP..][..sb], w);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::probe::{Cost, Items};
    use crate::access::timed::replay;
    use crate::access::{Occupied, Term};
    use crate::bs1::formats::t56_bitmap_sizes::tests::{FILLS, list};
    use crate::bs1::superblock_maxima;

    /// Checks the counting reader and both paths of the timed reader on every superblock.
    /// `Term` panics on a wrong counted answer.
    fn check(docs: u32, sb: u32, list: &[Posting]) {
        let g = Geometry { docs, sb };
        let index = Occupied::new(g, list);
        let mut term = Term::new(g, &Reader, list, &index);
        let all: Vec<u32> = (0..g.superblocks() as u32).collect();
        let mut want = Tally::default();
        for c in [term.maxima(), term.query(&all).with_empty] {
            want.positions += c.items.positions;
            want.impacts += c.items.impacts;
        }
        let stored = Stored::new(term.encoded());
        let mut bounds = vec![0u16; g.superblocks()];
        for (j, m) in superblock_maxima(list, sb) {
            bounds[j as usize] = 3 * u16::from(m);
        }
        let mut scores = vec![0u16; sb as usize * g.superblocks()];
        for &(d, v) in list {
            scores[d as usize] = 3 * u16::from(v);
        }
        for simd in [false, true] {
            let mut states = [Reader::state(g)];
            // Only ever switches the fast path off.
            states[0].simd &= simd;
            // Twice, to see that `reset` forgets the first replay.
            for _ in 0..2 {
                let (mut ub, mut got) = (vec![0; g.superblocks()], Tally::default());
                let mut blocks = scores.chunks(sb as usize);
                replay::<Reader, true>(
                    g,
                    &[(&stored, 3)],
                    &all,
                    &mut states,
                    &mut ub,
                    &mut got,
                    |acc| assert_eq!(&acc[..sb as usize], blocks.next().unwrap()),
                );
                assert!(blocks.next().is_none());
                assert_eq!(ub, bounds);
                assert_eq!(got, want);
            }
        }
    }

    /// The occupied groups `groups` with every filling, at the document level and then spread
    /// out to get the same groups at the superblock level.
    fn both(groups: &[u32]) {
        let slots = 256 * (groups.last().unwrap() + 1);
        for fill in FILLS {
            let list = list(groups, fill);
            for sb in [32, 64, 128] {
                check(slots, sb, &list);
            }
            let spread: Vec<_> = list.iter().map(|&(d, v)| (64 * d + d % 64, v)).collect();
            check(64 * slots, 64, &spread);
        }
    }

    #[test]
    fn numbers_of_groups() {
        for n in [1, 31, 32, 33, 64, 65] {
            both(&(0..n).map(|i| 3 * i).collect::<Vec<_>>());
        }
    }

    #[test]
    fn word_and_rank_span_edges() {
        both(&[63, 64, 511, 512, 513]);
        both(&[0, 62, 63, 64, 65, 510, 511, 512, 513, 1024]);
    }

    #[test]
    fn no_postings_and_a_short_last_group() {
        check(70_000, 64, &[]);
        check(519, 64, &[(518, 255)]);
        check(519, 64, &[(0, 1), (518, 255)]);
    }

    #[test]
    fn both_sums_agree() {
        if !simd_available() {
            eprintln!("SKIPPED the fast path: no AVX2");
        }
        let test = |kinds: [u8; 32]| {
            for n in 0..32 {
                let want: usize = kinds[..n].iter().map(|&k| group_words(k)).sum();
                for simd in [false, simd_available()] {
                    assert_eq!(sum_words(&kinds, n, simd), want, "{kinds:?}, first {n}");
                }
            }
        };
        // Every kind there is (0 only as padding), alone and mixed.
        for kind in 0..=64 {
            test([kind; 32]);
        }
        assert_eq!(sum_words(&[8; 32], 31, simd_available()), 31 * 128);
        let mut seed = 7u32;
        for _ in 0..1000 {
            test(std::array::from_fn(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let kinds = if seed >> 31 == 0 { 8 } else { 64 };
                1 + ((seed >> 16) % kinds) as u8
            }));
        }
        // Bytes past the chunk's last group may be payload, so anything.
        let mut kinds = [255; 32];
        kinds[..3].copy_from_slice(&[8, 9, 64]);
        for simd in [false, simd_available()] {
            assert_eq!(sum_words(&kinds, 3, simd), 128 + 1 + 56);
        }
    }

    #[test]
    fn costs_by_hand() {
        let g = Geometry { docs: 1024, sb: 64 };
        let list = [(5, 3), (70, 9), (600, 200)];
        let index = Occupied::new(g, &list);
        let mut term = Term::new(g, &Reader, &list, &index);
        let cost = |bytes, directory| Cost {
            bytes,
            regions: 1,
            items: Items {
                positions: 3,
                impacts: 3,
                directory,
            },
        };
        // Count, bitmap word, kind, three pairs.
        assert_eq!(term.maxima(), cost(4 + 8 + 1 + 6, 1));
        // Count, word, rank and base once; the kinds of groups 0 and 2; three pairs. The
        // place of group 2 needs the length of group 0: one more directory item.
        let q = term.query(&[0, 1, 9]);
        assert_eq!(q.cursor, cost(4 + 8 + 4 + 4 + 2 + 6, 3));
        // Superblock 12 lies in the empty group 3: one more bit, no more bytes.
        let q = term.query(&[0, 1, 9, 12]);
        assert_eq!(q.with_empty, cost(28, 4));
    }
}
