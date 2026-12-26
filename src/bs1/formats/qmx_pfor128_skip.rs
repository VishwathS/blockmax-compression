//! `pfor128_skip` with its document gaps in a QMX-style code instead of patched blocks.
//!
//! QMX (Trotman 2014) packs as many numbers as fit into each 128-bit or 256-bit word, all at
//! one width, and keeps the widths apart from the words, in selector bytes with a repeat
//! count. This is QMX-STYLE: written from that published idea, in blocks of 128 gaps, and not
//! checked against the author's code.
//!
//! All integers are little-endian. An empty term is 0 bytes at both levels.
//!
//! `blocks` (does not depend on the superblock size):
//! - u32: number of postings; every block holds 128, the last one may be shorter;
//! - one 9-byte skip entry per block: u32 last document, u32 offset of the block's payload in
//!   `blocks`, one byte for the values (width and exception bit, as in `pfor128_skip`);
//! - one payload per block: the values exactly as `pfor128_skip` writes them, then the
//!   selector bytes of the gaps, then their words. The items are the gaps minus 1, counted as
//!   in `pfor128_skip`.
//!
//! A selector byte has a case (an index into [`CASES`]) in the high 4 bits and the number of
//! consecutive words of that case, minus 1, in the low 4 bits. A case is a width and a number
//! of items per word. In a 16-byte word, item i sits in 32-bit lane i mod 4 at bit
//! (i div 4) x width; in a 32-byte word the same holds with 64-bit lanes. Case 0 has no word:
//! all remaining items of the block are 0.
//!
//! The encoder is greedy: the smallest width at which the next items fit, as many as the word
//! holds or as many as are left. Missing items of the last word are 0, and the trailing zero
//! bytes of a block's last word are not stored. The number of selectors is not stored either:
//! they end where their items reach the length of the block. The last word ends where the
//! payload ends (the next entry's offset, or the end of the level).
//!
//! `superblocks`: byte for byte that of `pfor128_skip`.

use bitpacking::{BitPacker, BitPacker4x};

use super::bic_pfor32_sbd_dir::word;
use super::bp128_skip::{BLOCK, Bp128Skip, HEADER, block_len, encode_superblocks, offset};
use super::pfor128_skip::{SPARE, push_part, sum_gaps, sum_gaps_scalar, unpack_part};
use crate::bs1::{Bs1Format, Encoded, Posting};

pub struct QmxPfor128Skip;

/// Bytes of one skip entry.
pub(crate) const SKIP: usize = 9;
/// Items a buffer for gaps must hold: the last word starts below 128 and may write 128 more.
pub(crate) const ROOM: usize = 2 * BLOCK;

/// (width, items per word, bytes per word), by rising width.
const CASES: [(usize, usize, usize); 15] = [
    // No word; "128 items" because it always reaches the end of the block.
    (0, 128, 0),
    (1, 128, 16),
    (2, 64, 16),
    (3, 40, 16),
    (4, 32, 16),
    (5, 24, 16),
    (6, 20, 16),
    (7, 36, 32),
    (8, 16, 16),
    (9, 28, 32),
    (10, 12, 16),
    (12, 20, 32),
    (16, 8, 16),
    (21, 12, 32),
    (32, 4, 16),
];

pub(crate) struct Skip {
    pub(crate) last: u32,
    pub(crate) payload: usize,
    values: u8,
}

impl Skip {
    #[inline(always)]
    pub(crate) fn parse(e: &[u8]) -> Self {
        Self {
            last: word(e, 0),
            payload: word(e, 4) as usize,
            values: e[8],
        }
    }
}

/// Appends the selectors and the words of one block's gaps.
fn push_gaps(out: &mut Vec<u8>, items: &[u32]) {
    let mut words = Vec::new();
    let first_selector = out.len();
    let mut rest = items;
    while !rest.is_empty() {
        let fits = |&(width, n, _): &(usize, usize, usize)| {
            let mut next = rest.iter().take(n);
            next.all(|&x| u64::from(x) < 1 << width)
        };
        // Width 32 always fits. Case 0 looks at all remaining items, at most 128.
        let case = CASES.iter().position(fits).unwrap();
        let (width, n, bytes) = CASES[case];
        let (own, after) = rest.split_at(n.min(rest.len()));

        let mut lanes = [0u64; 4];
        for (i, &x) in own.iter().enumerate() {
            lanes[i % 4] |= u64::from(x) << (i / 4 * width);
        }
        for lane in lanes {
            words.extend_from_slice(&lane.to_le_bytes()[..bytes / 4]);
        }

        let repeats = out.len() > first_selector
            && usize::from(out[out.len() - 1] >> 4) == case
            && out[out.len() - 1] & 15 < 15;
        if repeats {
            *out.last_mut().unwrap() += 1;
        } else {
            out.push((case as u8) << 4);
        }
        rest = after;
    }
    // A word of zeros is only written if a larger item comes after it (else case 0 would have
    // been taken). So the last word is never all 0, and this stops inside it.
    while words.last() == Some(&0) {
        words.pop();
    }
    out.extend(words);
}

/// Where the words start: after the selectors from `at` on that cover `len` items.
#[inline(always)]
fn selectors_end(b: &[u8], mut at: usize, len: usize) -> usize {
    let mut items = 0;
    while items < len {
        let s = b[at];
        items += CASES[usize::from(s >> 4)].1 * (usize::from(s & 15) + 1);
        at += 1;
    }
    at
}

/// Which decoder to use for the gaps. The field is private, so that `avx2` is only true
/// after the check.
#[derive(Clone, Copy)]
pub(crate) struct GapDecoder {
    avx2: bool,
}

impl GapDecoder {
    /// The reference decoder.
    pub(crate) fn scalar() -> Self {
        Self { avx2: false }
    }

    /// The vector decoder if this CPU can run it.
    pub(crate) fn best() -> Self {
        #[cfg(target_arch = "x86_64")]
        let avx2 = is_x86_feature_detected!("avx2");
        #[cfg(not(target_arch = "x86_64"))]
        let avx2 = false;
        Self { avx2 }
    }

    /// Decodes the gap part from `b[at]` to the end of `b` into the first `len` items of
    /// `out`. The items after them may be overwritten with anything.
    #[inline(always)]
    fn unpack(self, b: &[u8], at: usize, len: usize, out: &mut [u32; ROOM]) {
        #[cfg(target_arch = "x86_64")]
        if self.avx2 {
            // SAFETY: `best` found AVX2 on this CPU.
            return unsafe { vector::unpack(b, at, len, out) };
        }
        unpack_scalar(b, at, len, out);
    }
}

fn unpack_scalar(b: &[u8], first: usize, len: usize, out: &mut [u32; ROOM]) {
    let words = selectors_end(b, first, len);
    let (mut at, mut start) = (words, 0);
    for &s in &b[first..words] {
        let (width, n, bytes) = CASES[usize::from(s >> 4)];
        for _ in 0..=s & 15 {
            let mut copy = [0u8; 32];
            let stored = &b[at..(at + bytes).min(b.len())];
            copy[..stored.len()].copy_from_slice(stored);
            let end = (start + n).min(len);
            for (i, x) in out[start..end].iter_mut().enumerate() {
                let mut lane = [0u8; 8];
                lane[..bytes / 4].copy_from_slice(&copy[i % 4 * (bytes / 4)..][..bytes / 4]);
                let shifted = u64::from_le_bytes(lane) >> (i / 4 * width);
                *x = (shifted & ((1 << width) - 1)) as u32;
            }
            at += stored.len();
            start = end;
        }
    }
    debug_assert_eq!(at, b.len());
}

#[cfg(target_arch = "x86_64")]
mod vector {
    use std::arch::x86_64::*;

    use super::{ROOM, selectors_end};

    /// 16-byte words: one shift and one mask per row of 4 items.
    #[inline]
    #[target_feature(enable = "avx2")]
    fn narrow<const W: i32>(word: &[u8; 16], out: &mut [u32]) {
        let mask = _mm_set1_epi32((u32::MAX >> (32 - W)) as i32);
        // SAFETY: reads the 16 bytes of `word`; needs no alignment.
        let mut v = unsafe { _mm_loadu_si128(word.as_ptr().cast()) };
        for four in out.as_chunks_mut::<4>().0 {
            // SAFETY: writes the 16 bytes of `four`; needs no alignment.
            unsafe { _mm_storeu_si128(four.as_mut_ptr().cast(), _mm_and_si128(v, mask)) };
            v = _mm_srli_epi32::<W>(v);
        }
    }

    /// 32-byte words: the same with 64-bit lanes, whose low halves are then moved together.
    #[inline]
    #[target_feature(enable = "avx2")]
    fn wide<const W: i32>(word: &[u8; 32], out: &mut [u32]) {
        let mask = _mm256_set1_epi64x((1 << W) - 1);
        let low_halves = _mm256_setr_epi32(0, 2, 4, 6, 0, 2, 4, 6);
        // SAFETY: reads the 32 bytes of `word`; needs no alignment.
        let mut v = unsafe { _mm256_loadu_si256(word.as_ptr().cast()) };
        for four in out.as_chunks_mut::<4>().0 {
            let row = _mm256_permutevar8x32_epi32(_mm256_and_si256(v, mask), low_halves);
            // SAFETY: writes the 16 bytes of `four`; needs no alignment.
            unsafe { _mm_storeu_si128(four.as_mut_ptr().cast(), _mm256_castsi256_si128(row)) };
            v = _mm256_srli_epi64::<W>(v);
        }
    }

    #[target_feature(enable = "avx2")]
    pub(super) fn unpack(b: &[u8], first: usize, len: usize, out: &mut [u32; ROOM]) {
        let words = selectors_end(b, first, len);
        let (mut at, mut start) = (words, 0);
        for &s in &b[first..words] {
            // All words of one selector. Whole rows are written, also past `len`.
            macro_rules! run {
                ($unpack:ident, $width:literal, $items:literal, $bytes:literal) => {
                    for _ in 0..=s & 15 {
                        let mut last;
                        let word: &[u8; $bytes] = match b[at..].first_chunk() {
                            Some(whole) => whole,
                            None => {
                                // The block's last word, without its trailing zero bytes. What
                                // follows it in the level belongs to something else.
                                last = [0; $bytes];
                                last[..b.len() - at].copy_from_slice(&b[at..]);
                                &last
                            }
                        };
                        $unpack::<$width>(word, &mut out[start..start + $items]);
                        at = (at + $bytes).min(b.len());
                        start += $items;
                    }
                };
            }
            match s >> 4 {
                0 => out[start..len].fill(0),
                1 => run!(narrow, 1, 128, 16),
                2 => run!(narrow, 2, 64, 16),
                3 => run!(narrow, 3, 40, 16),
                4 => run!(narrow, 4, 32, 16),
                5 => run!(narrow, 5, 24, 16),
                6 => run!(narrow, 6, 20, 16),
                7 => run!(wide, 7, 36, 32),
                8 => run!(narrow, 8, 16, 16),
                9 => run!(wide, 9, 28, 32),
                10 => run!(narrow, 10, 12, 16),
                11 => run!(wide, 12, 20, 32),
                12 => run!(narrow, 16, 8, 16),
                13 => run!(wide, 21, 12, 32),
                14 => run!(narrow, 32, 4, 16),
                _ => unreachable!("selectors_end has looked every case up"),
            }
        }
        debug_assert_eq!(at, b.len());
    }
}

/// Decodes a block of `len` postings into the first `len` items of `docs` and `values`. `b` is
/// the payload and exactly [`SPARE`] more bytes (of any content). `from` is the lowest
/// document the block could hold: 0 for the first block, else one more than the last document
/// of the block before.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn unpack_block(
    packer: BitPacker4x,
    decoder: GapDecoder,
    b: &[u8],
    skip: &Skip,
    from: u32,
    len: usize,
    docs: &mut [u32; ROOM],
    values: &mut [u32; BLOCK],
) {
    let at = unpack_part(packer, b, 0, skip.values, len, values);
    decoder.unpack(&b[..b.len() - SPARE], at, len, docs);
    if len == BLOCK {
        sum_gaps(from, docs.first_chunk_mut().unwrap());
    } else {
        sum_gaps_scalar(from, &mut docs[..len]);
    }
}

fn encode_documents(postings: &[Posting]) -> Vec<u8> {
    let packer = BitPacker4x::new();
    let mut out = Vec::with_capacity(HEADER + 3 * postings.len());
    out.extend(offset(postings.len()));
    out.resize(HEADER + SKIP * postings.len().div_ceil(BLOCK), 0);
    let mut next = 0;
    for (number, block) in postings.chunks(BLOCK).enumerate() {
        let payload = offset(out.len());
        let (mut gaps, mut values) = ([0; BLOCK], [0; BLOCK]);
        for (i, &(d, v)) in block.iter().enumerate() {
            gaps[i] = d - next;
            values[i] = u32::from(v);
            next = d + 1;
        }
        let value_code = push_part(&mut out, packer, &values[..block.len()]);
        push_gaps(&mut out, &gaps[..block.len()]);
        let entry = &mut out[HEADER + SKIP * number..][..SKIP];
        entry[..4].copy_from_slice(&(next - 1).to_le_bytes());
        entry[4..8].copy_from_slice(&payload);
        entry[8] = value_code;
    }
    out
}

impl Bs1Format for QmxPfor128Skip {
    fn name(&self) -> &'static str {
        "qmx_pfor128_skip"
    }

    fn describe(&self) -> &'static str {
        "An ordinary inverted index in blocks of 128 postings: document gaps in a QMX-style code \
         (16- or 32-byte words of equally wide numbers, widths in separate selector bytes), \
         patched bit-packed values and a 9-byte skip entry per block; superblock numbers and \
         maxima as in pfor128_skip."
    }

    fn encode(&self, _: u32, sb: u32, postings: &[Posting]) -> Encoded {
        if postings.is_empty() {
            return Encoded::default();
        }
        Encoded {
            blocks: encode_documents(postings),
            superblocks: encode_superblocks(sb, postings),
        }
    }

    fn decode_blocks(&self, _: u32, _: u32, enc: &Encoded) -> Vec<Posting> {
        if enc.blocks.is_empty() {
            return Vec::new();
        }
        let b = [&enc.blocks[..], &[0; SPARE]].concat();
        let count = word(&b, 0) as usize;
        let (packer, decoder) = (BitPacker4x::new(), GapDecoder::scalar());
        let (mut docs, mut values) = ([0; ROOM], [0; BLOCK]);
        let mut out = Vec::with_capacity(count);
        let mut from = 0;
        let blocks = count.div_ceil(BLOCK);
        for number in 0..blocks {
            let at = HEADER + SKIP * number;
            let skip = Skip::parse(&b[at..at + SKIP]);
            let end = if number + 1 < blocks {
                word(&b, at + SKIP + 4) as usize
            } else {
                enc.blocks.len()
            };
            let len = block_len(count, number);
            let bytes = &b[skip.payload..end + SPARE];
            unpack_block(
                packer,
                decoder,
                bytes,
                &skip,
                from,
                len,
                &mut docs,
                &mut values,
            );
            out.extend(docs[..len].iter().zip(&values).map(|(&d, &v)| (d, v as u8)));
            from = skip.last + 1;
        }
        out
    }

    fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        Bp128Skip.decode_superblocks(docs, sb, enc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bs1::formats::pfor128_skip::Pfor128Skip;
    use crate::bs1::formats::pfor128_skip::tests::{edge_lists, part_sizes};
    use crate::bs1::superblock_maxima;

    fn width(x: u32) -> usize {
        (0..=32).find(|&w| u64::from(x) < 1 << w).unwrap()
    }

    /// Length of the gap part, from the rules alone (nothing is packed).
    fn gap_bytes(items: &[u32]) -> usize {
        let (mut at, mut selectors, mut words, mut dropped) = (0, 0, 0, 0);
        let (mut before, mut run) = (99, 0);
        while at < items.len() {
            let (w, n, bytes) = *CASES
                .iter()
                .find(|c| items[at..].iter().take(c.1).all(|&x| width(x) <= c.0))
                .unwrap();
            if w != before || run == 16 {
                selectors += 1;
                run = 0;
            }
            (before, run) = (w, run + 1);
            words += bytes;
            if bytes > 0 {
                // The highest bit set in this word; only the last word's counts in the end.
                let own = items[at..].iter().take(n).enumerate();
                let used = own.filter(|x| *x.1 > 0);
                let top = used.map(|(i, &x)| i % 4 * bytes * 2 + i / 4 * w + width(x));
                dropped = bytes - top.max().unwrap_or(0).div_ceil(8);
            }
            at += n;
        }
        selectors + words - dropped
    }

    /// Encodes a gap part, checks its length and both decoders, and returns its bytes.
    fn check_gaps(items: &[u32]) -> Vec<u8> {
        let mut bytes = vec![];
        push_gaps(&mut bytes, items);
        assert_eq!(bytes.len(), gap_bytes(items), "{items:?}");
        for decoder in [GapDecoder::scalar(), GapDecoder::best()] {
            // Old contents must not show through.
            let mut out = [u32::MAX; ROOM];
            decoder.unpack(&bytes, 0, items.len(), &mut out);
            assert_eq!(out[..items.len()], *items);
        }
        bytes
    }

    #[test]
    fn edge_cases_round_trip_with_the_expected_sizes() {
        let (docs, lists) = edge_lists();
        for p in &lists {
            let same = QmxPfor128Skip.encode(docs, 32, p).blocks;
            let mut expected = if p.is_empty() { 0 } else { 4 };
            let mut next = 0;
            for block in p.chunks(128) {
                let (mut gaps, mut values) = (vec![], vec![]);
                for &(d, v) in block {
                    gaps.push(d - next);
                    values.push(u32::from(v));
                    next = d + 1;
                }
                check_gaps(&gaps);
                expected += 9 + part_sizes(&values).0 + gap_bytes(&gaps);
            }
            assert_eq!(same.len(), expected);
            for sb in [32, 64, 128] {
                let enc = QmxPfor128Skip.encode(docs, sb, p);
                assert_eq!(enc.blocks, same, "the document level depends on sb");
                assert_eq!(QmxPfor128Skip.decode_blocks(docs, sb, &enc), *p);
                let maxima = QmxPfor128Skip.decode_superblocks(docs, sb, &enc);
                assert_eq!(maxima, superblock_maxima(p, sb));
                let patched = Pfor128Skip.encode(docs, sb, p);
                assert_eq!(enc.superblocks, patched.superblocks);
            }
        }
    }

    #[test]
    fn every_case_full_and_partly_used() {
        for (case, &(w, n, bytes)) in CASES.iter().enumerate().skip(1) {
            let largest = ((1u64 << w) - 1) as u32;
            let selector = (case as u8) << 4;
            for len in [n, n - 1, n - 2, n / 2 + 1, 2, 1] {
                // One word, with all items large, then only the first or only the last.
                let part = check_gaps(&vec![largest; len]);
                assert_eq!(part[0], selector);
                assert!(part.len() <= 1 + bytes);
                if len == n {
                    // Lanes with unused top bits still end in a byte that is not 0.
                    assert_eq!(part.len(), 1 + bytes);
                }
                let mut items = vec![0; len];
                items[0] = largest;
                assert_eq!(check_gaps(&items)[0], selector);
                // Here a narrower word may take the zeros in front.
                items.reverse();
                check_gaps(&items);
            }
            // A whole block of them, and a word followed by other cases.
            let part = check_gaps(&[largest; 128]);
            let words = 128usize.div_ceil(n);
            let run = |i: usize| selector | ((words - 16 * i).min(16) as u8 - 1);
            let runs: Vec<u8> = (0..words.div_ceil(16)).map(run).collect();
            assert_eq!(part[..runs.len()], runs);
            let mut items = vec![largest; n];
            items.extend([0, 3, 70_000, 1, 0, 0, 900, 0, 0]);
            items.truncate(128);
            check_gaps(&items);
        }
    }

    #[test]
    fn items_sit_where_the_format_says() {
        for (case, &(w, n, bytes)) in CASES.iter().enumerate().skip(1) {
            // Only the top bit of every item is set.
            let part = check_gaps(&vec![1 << (w - 1); n]);
            let mut expected = vec![0u8; 1 + bytes];
            expected[0] = (case as u8) << 4;
            for i in 0..n {
                let bit = i % 4 * (2 * bytes) + i / 4 * w + w - 1;
                expected[1 + bit / 8] |= 1 << (bit % 8);
            }
            assert_eq!(part, expected);
        }
    }

    #[test]
    fn a_selector_repeats_at_most_16_words() {
        let part = check_gaps(&[u32::MAX; 128]);
        assert_eq!(part.len(), 2 + 512);
        assert_eq!(part[..2], [0xEF, 0xEF]);
        // 16 words are one selector, 17 are two.
        assert_eq!(check_gaps(&[u32::MAX; 64]).len(), 1 + 256);
        assert_eq!(check_gaps(&[u32::MAX; 68]).len(), 2 + 272);
    }

    #[test]
    fn zeros_have_no_word() {
        for len in [1, 5, 127, 128] {
            assert_eq!(check_gaps(&vec![0; len]), [0]);
        }
        // One word of 4 items of 32 bits, then zeros up to the end of the block.
        let mut items = [0; 128];
        items[..4].fill(u32::MAX);
        let part = check_gaps(&items);
        assert_eq!((part.len(), part[0], part[1]), (2 + 16, 0xE0, 0x00));
    }

    #[test]
    fn a_word_of_zeros_before_a_large_item_is_stored_whole() {
        // 64 zeros do not reach the end of the block, so they take a word of 64 x 2 bits.
        let mut items = [0; 65];
        items[64] = 1 << 31;
        let mut expected = vec![0x20, 0xE0];
        expected.extend([0; 16 + 3]);
        expected.push(0x80);
        assert_eq!(check_gaps(&items), expected);
    }

    #[test]
    fn trailing_zero_bytes_are_dropped() {
        // One item in lane 0: 1 byte of 16, and 1 of 32.
        assert_eq!(check_gaps(&[200]), [0x80, 200]);
        assert_eq!(check_gaps(&[100]), [0x70, 100]);
        // A zero byte inside a word stays.
        assert_eq!(check_gaps(&[1 << 31]), [0xE0, 0, 0, 0, 0x80]);
    }

    #[test]
    fn both_decoders_agree_on_mixed_widths() {
        // A small generator (xorshift), so that the widths change within a block.
        let mut x = 2_463_534_242u32;
        let mut random = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x
        };
        for round in 0..3000 {
            let len = 1 + random() as usize % 128;
            let most = 1 + round % 24;
            let items: Vec<u32> = (0..len)
                .map(|_| {
                    let w = if random() % 9 == 0 { most } else { most / 3 };
                    random() & ((1 << w) - 1)
                })
                .collect();
            check_gaps(&items);
        }
    }

    #[test]
    fn hand_written_bytes() {
        // Gaps minus 1: seven zeros and 1000. Values: seven ones and 255.
        let mut p: Vec<Posting> = (0..7).map(|d| (d, 1)).collect();
        p.push((1007, 255));
        #[rustfmt::skip]
        let blocks = [
            8, 0, 0, 0, // postings
            0xEF, 0x03, 0, 0, 13, 0, 0, 0, 0x81, // last document, offset, values: width 1, patched
            0xFF, 1, 7, 7, 127, // eight 1 bits; one exception of 7 bits at place 7: 255 >> 1
            0xA0, // one word of 12 items of 10 bits
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, // lanes 0 to 2
            0x00, 0xA0, 0x0F, // lane 3: 1000 << 10, without its last byte
        ];
        assert_eq!(QmxPfor128Skip.encode(2000, 64, &p).blocks, blocks);
    }
}
