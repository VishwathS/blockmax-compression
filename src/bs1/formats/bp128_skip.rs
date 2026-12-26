//! An ordinary compressed inverted index: blocks of 128 postings with bit-packed document
//! gaps and values, and one skip entry per block.
//!
//! All integers are little-endian. An empty term is 0 bytes at both levels.
//!
//! `blocks` (does not depend on the superblock size):
//! - u32: number of postings; every block holds 128, the last one may be shorter;
//! - one 10-byte skip entry per block: u32 last document, u32 offset of the block's payload
//!   in `blocks`, u8 gap width, u8 value width;
//! - one payload per block: the gaps minus 1, then the values, each part packed at the width
//!   of its largest item. The first gap counts from the last document of the block before; the
//!   first block of a term starts from "none", so that its first item is the document itself.
//!   Full blocks use the layout of `bitpacking::BitPacker4x`. A short block is a plain bit
//!   stream, least significant bit first, each part filled up to a whole byte.
//!
//! `superblocks` (as in `sb_containers`, without the counts):
//! - u16: number of stored chunks of 256 superblocks;
//! - one 11-byte entry per chunk: u16 chunk number, u8 n - 1 (n = occupied superblocks in the
//!   chunk), u32 offset of its body in `superblocks`, u32 number of the first posting block
//!   that reaches into the chunk;
//! - one body per chunk: the superblock numbers inside the chunk (n bytes if n < 32, else a
//!   32-byte bitmap), then n maxima.

use bitpacking::{BitPacker, BitPacker4x};

use super::bic_pfor32_sbd_dir::word;
use super::sb_containers::{CHUNK, ENTRY, entries, push_bitmap};
use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};
use crate::lab::posting::BitWriter;

pub struct Bp128Skip;

/// Postings per block.
pub(crate) const BLOCK: usize = BitPacker4x::BLOCK_LEN;
/// Bytes of the posting count, in front of the skip entries.
pub(crate) const HEADER: usize = 4;
/// Bytes of one skip entry.
pub(crate) const SKIP: usize = 10;
/// From this many occupied superblocks on, their numbers are a 32-byte bitmap.
const DENSE: usize = 32;

/// The part of a skip entry that is needed to decode the block.
pub(crate) struct Skip {
    pub(crate) last: u32,
    pub(crate) payload: usize,
    gap_width: u8,
    value_width: u8,
}

impl Skip {
    #[inline(always)]
    pub(crate) fn parse(e: &[u8]) -> Self {
        Self {
            last: word(e, 0),
            payload: word(e, 4) as usize,
            gap_width: e[8],
            value_width: e[9],
        }
    }

    /// Bytes of the gaps and of the values of a block with `len` postings. For 128 postings
    /// this is also what `BitPacker4x` writes: 16 bytes per bit of width.
    #[inline(always)]
    fn part_bytes(&self, len: usize) -> (usize, usize) {
        let bytes = |width: u8| (len * usize::from(width)).div_ceil(8);
        (bytes(self.gap_width), bytes(self.value_width))
    }

    #[inline(always)]
    pub(crate) fn payload_bytes(&self, len: usize) -> usize {
        let (gaps, values) = self.part_bytes(len);
        gaps + values
    }
}

/// Postings in block `number` of a term with `count` postings.
#[inline(always)]
pub(crate) fn block_len(count: usize, number: usize) -> usize {
    (count - BLOCK * number).min(BLOCK)
}

/// Decodes a block of `len` postings into the first `len` items of `docs` and `values`.
/// `from` is the lowest document the block could hold: 0 for the first block, else one more
/// than the last document of the block before.
#[inline]
pub(crate) fn unpack_block(
    packer: BitPacker4x,
    payload: &[u8],
    skip: &Skip,
    from: u32,
    len: usize,
    docs: &mut [u32; BLOCK],
    values: &mut [u32; BLOCK],
) {
    let (gaps, packed) = payload.split_at(skip.part_bytes(len).0);
    if len == BLOCK {
        // `None` (from = 0) stands for "no document before".
        packer.decompress_strictly_sorted(from.checked_sub(1), gaps, docs, skip.gap_width);
        packer.decompress(packed, values, skip.value_width);
        return;
    }
    unpack_stream(gaps, skip.gap_width, &mut docs[..len]);
    let mut next = from;
    for d in &mut docs[..len] {
        *d += next;
        next = *d + 1;
    }
    unpack_stream(packed, skip.value_width, &mut values[..len]);
}

/// Reads `out.len()` (at most 127) items of a plain bit stream.
fn unpack_stream(bytes: &[u8], width: u8, out: &mut [u32]) {
    // A copy with zeros after it, so that every 8-byte load stays inside.
    let mut padded = [0u8; 4 * BLOCK + 8];
    padded[..bytes.len()].copy_from_slice(bytes);
    let width = usize::from(width);
    for (i, x) in out.iter_mut().enumerate() {
        let bit = i * width;
        let load = u64::from_le_bytes(padded[bit / 8..bit / 8 + 8].try_into().unwrap());
        *x = ((load >> (bit % 8)) & ((1 << width) - 1)) as u32;
    }
}

/// Appends items as a plain bit stream, filled up to a whole byte.
pub(crate) fn push_stream(out: &mut Vec<u8>, items: &[u32], width: u8) {
    let mut bits = BitWriter::default();
    for &x in items {
        bits.push(u64::from(x), usize::from(width));
    }
    let bytes = bits.words.iter().flat_map(|w| w.to_le_bytes());
    out.extend(bytes.take(bits.len.div_ceil(8)));
}

/// The first block in `lo..blocks` whose last document (given by `last`) is at or after
/// `start`; there must be one. Steps of 1, 2, 4, ... and then a binary search, because the
/// block is usually close to `lo`. Both readers use it, so they look at the same entries.
#[inline(always)]
pub(crate) fn find_block(
    mut lo: usize,
    blocks: usize,
    start: u32,
    mut last: impl FnMut(usize) -> u32,
) -> usize {
    debug_assert!(lo < blocks);
    let mut step = 1;
    while lo + step - 1 < blocks && last(lo + step - 1) < start {
        lo += step;
        step *= 2;
    }
    // The answer is in lo..=hi.
    let mut hi = (lo + step - 1).min(blocks - 1);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if last(mid) < start {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}

pub(crate) fn offset(n: usize) -> [u8; 4] {
    u32::try_from(n).expect("offset exceeds u32").to_le_bytes()
}

fn encode_documents(postings: &[Posting]) -> Vec<u8> {
    let width = |items: &[u32]| (32 - items.iter().max().unwrap().leading_zeros()) as u8;
    let packer = BitPacker4x::new();
    let mut out = Vec::with_capacity(HEADER + 3 * postings.len());
    out.extend(offset(postings.len()));
    out.resize(HEADER + SKIP * postings.len().div_ceil(BLOCK), 0);
    let mut before = None;
    for (number, block) in postings.chunks(BLOCK).enumerate() {
        let payload = offset(out.len());
        let (mut docs, mut gaps, mut values) = ([0; BLOCK], [0; BLOCK], [0; BLOCK]);
        let mut next = before.map_or(0, |d: u32| d + 1);
        for (i, &(d, v)) in block.iter().enumerate() {
            docs[i] = d;
            gaps[i] = d - next;
            values[i] = u32::from(v);
            next = d + 1;
        }
        let k = block.len();
        let (gap_width, value_width) = (width(&gaps[..k]), width(&values[..k]));
        if k == BLOCK {
            let mut packed = [0u8; 4 * BLOCK];
            let n = packer.compress_strictly_sorted(before, &docs, &mut packed, gap_width);
            out.extend_from_slice(&packed[..n]);
            let n = packer.compress(&values, &mut packed, value_width);
            out.extend_from_slice(&packed[..n]);
        } else {
            push_stream(&mut out, &gaps[..k], gap_width);
            push_stream(&mut out, &values[..k], value_width);
        }
        let last = docs[k - 1];
        let entry = &mut out[HEADER + SKIP * number..][..SKIP];
        entry[..4].copy_from_slice(&last.to_le_bytes());
        entry[4..8].copy_from_slice(&payload);
        entry[8] = gap_width;
        entry[9] = value_width;
        before = Some(last);
    }
    out
}

pub(crate) fn encode_superblocks(sb: u32, postings: &[Posting]) -> Vec<u8> {
    let maxima = superblock_maxima(postings, sb);
    let chunks: Vec<_> = maxima.chunk_by(|a, b| a.0 / CHUNK == b.0 / CHUNK).collect();
    let count = u16::try_from(chunks.len()).expect("too many chunks for a u16 count");
    let bodies_at = 2 + chunks.len() * ENTRY;
    let mut out = count.to_le_bytes().to_vec();
    let mut bodies = Vec::new();
    for chunk in chunks {
        let number = chunk[0].0 / CHUNK;
        let first = postings.partition_point(|p| p.0 / sb / CHUNK < number);
        out.extend(
            u16::try_from(number)
                .expect("chunk number exceeds u16")
                .to_le_bytes(),
        );
        out.push((chunk.len() - 1) as u8);
        out.extend(offset(bodies_at + bodies.len()));
        out.extend(offset(first / BLOCK));
        let locals = chunk.iter().map(|m| m.0 % CHUNK);
        if chunk.len() < DENSE {
            bodies.extend(locals.map(|l| l as u8));
        } else {
            push_bitmap(&mut bodies, 32, locals);
        }
        bodies.extend(chunk.iter().map(|m| m.1));
    }
    out.extend(bodies);
    out
}

impl Bs1Format for Bp128Skip {
    fn name(&self) -> &'static str {
        "bp128_skip"
    }

    fn describe(&self) -> &'static str {
        "An ordinary inverted index: blocks of 128 postings with document gaps and values each \
         bit-packed at the width of the block's largest one, and a 10-byte skip entry per block; \
         superblock numbers and maxima are stored in chunks of 256 superblocks."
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
        let b = &enc.blocks[..];
        if b.is_empty() {
            return Vec::new();
        }
        let count = word(b, 0) as usize;
        let packer = BitPacker4x::new();
        let (mut docs, mut values) = ([0; BLOCK], [0; BLOCK]);
        let mut out = Vec::with_capacity(count);
        let mut from = 0;
        for number in 0..count.div_ceil(BLOCK) {
            let skip = Skip::parse(&b[HEADER + SKIP * number..][..SKIP]);
            let len = block_len(count, number);
            let payload = &b[skip.payload..][..skip.payload_bytes(len)];
            unpack_block(packer, payload, &skip, from, len, &mut docs, &mut values);
            out.extend(docs[..len].iter().zip(&values).map(|(&d, &v)| (d, v as u8)));
            from = skip.last + 1;
        }
        out
    }

    fn decode_superblocks(&self, _: u32, _: u32, enc: &Encoded) -> Vec<Posting> {
        let b = &enc.superblocks[..];
        let mut out = Vec::new();
        for e in entries(b) {
            let first = CHUNK * u32::from(u16::from_le_bytes([e[0], e[1]]));
            let n = usize::from(e[2]) + 1;
            let body = &b[word(e, 3) as usize..];
            if n < DENSE {
                let list = body[..n].iter().zip(&body[n..2 * n]);
                out.extend(list.map(|(&l, &m)| (first + u32::from(l), m)));
            } else {
                let set = (0..CHUNK).filter(|&l| body[l as usize / 8] >> (l % 8) & 1 == 1);
                let maxima = &body[32..32 + n];
                out.extend(set.zip(maxima).map(|(l, &m)| (first + l, m)));
            }
        }
        out
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn value(d: u32) -> u8 {
        (d.wrapping_mul(2_654_435_761) >> 24) as u8 % 255 + 1
    }

    /// Number of documents, and lists that meet the format's edge cases in it.
    pub(crate) fn edge_lists() -> (u32, Vec<Vec<Posting>>) {
        let docs = 2_000_003;
        let list = |d: &mut dyn Iterator<Item = u32>| d.map(|d| (d, value(d))).collect::<Vec<_>>();
        let mut lists = vec![vec![], vec![(docs - 1, 255)]];
        for n in [1, 127, 128, 129, 256] {
            // From document 0, and up to the last document.
            lists.push(list(&mut (0..n).map(|i| 3 * i)));
            lists.push(list(&mut (0..n).rev().map(|i| docs - 1 - 7 * i)));
        }
        // Consecutive documents: gap width 0 from document 0 on.
        lists.push(list(&mut (0..128)));
        // The block boundaries 1128 and 1256 are inside a superblock at every size.
        lists.push(list(&mut (1000..1300)));
        // Gaps over one million, in a short block and in a full one.
        lists.push(vec![(0, 255), (1_500_000, 1)]);
        lists.push(list(&mut (0..64).chain(1_700_000..1_700_100)));
        lists.push((0..300).map(|i| (5 * i, 255)).collect());
        // Many blocks per chunk (bitmap of superblock numbers), then few, then none.
        lists.push(list(
            &mut (0..40_000)
                .chain((40_000..200_000).step_by(37))
                .chain((900_000..docs).step_by(9_001)),
        ));
        (docs, lists)
    }

    /// Expected (blocks, superblocks) lengths, computed from the postings alone.
    fn lengths(sb: u32, p: &[Posting]) -> (usize, usize) {
        if p.is_empty() {
            return (0, 0);
        }
        let bits = |x: u32| (0..=32).find(|&w| u64::from(x) < 1 << w).unwrap();
        let mut before = -1;
        let mut blocks = 4;
        for block in p.chunks(128) {
            let (mut gap, mut max) = (0, 0);
            for &(d, v) in block {
                gap = gap.max((i64::from(d) - before - 1) as u32);
                max = max.max(u32::from(v));
                before = i64::from(d);
            }
            let part = |w: usize| (block.len() * w).div_ceil(8);
            blocks += 10 + part(bits(gap)) + part(bits(max));
        }
        let superblocks = 2 + superblock_maxima(p, sb)
            .chunk_by(|a, b| a.0 / 256 == b.0 / 256)
            .map(|c| 11 + c.len().min(32) + c.len())
            .sum::<usize>();
        (blocks, superblocks)
    }

    #[test]
    fn edge_cases_round_trip_with_the_expected_sizes() {
        let (docs, lists) = edge_lists();
        for p in &lists {
            let same = Bp128Skip.encode(docs, 32, p).blocks;
            for sb in [32, 64, 128] {
                let enc = Bp128Skip.encode(docs, sb, p);
                assert_eq!((enc.blocks.len(), enc.superblocks.len()), lengths(sb, p));
                assert_eq!(enc.blocks, same, "the document level depends on sb");
                assert_eq!(Bp128Skip.decode_blocks(docs, sb, &enc), *p);
                let maxima = Bp128Skip.decode_superblocks(docs, sb, &enc);
                assert_eq!(maxima, superblock_maxima(p, sb));
                // Each chunk entry names the block of the chunk's first posting.
                for e in entries(&enc.superblocks) {
                    let start = u32::from(u16::from_le_bytes([e[0], e[1]])) * 256 * sb;
                    let first = p.iter().position(|x| x.0 >= start).unwrap();
                    assert_eq!(word(e, 7) as usize, first / 128);
                }
            }
        }
    }

    #[test]
    fn consecutive_documents_cost_no_gap_bits() {
        let p: Vec<Posting> = (0..128).map(|d| (d, 255)).collect();
        // Count, one skip entry, 128 values of 8 bits.
        let enc = Bp128Skip.encode(1000, 64, &p);
        assert_eq!(enc.blocks.len(), 4 + 10 + 128);
        assert_eq!(enc.blocks[12..14], [0, 8]);
    }

    #[test]
    fn hand_written_bytes() {
        let enc = Bp128Skip.encode(10_000, 32, &[(0, 5), (3, 9), (8223, 200)]);
        #[rustfmt::skip]
        let blocks = [
            3, 0, 0, 0, // postings
            0x1F, 0x20, 0, 0, 14, 0, 0, 0, 14, 8, // last document, offset, widths
            0x00, 0x80, 0x00, 0xB0, 0x01, 0x02, // gaps - 1 = 0, 2, 8219 in 14 bits each
            5, 9, 200,
        ];
        #[rustfmt::skip]
        let superblocks = [
            2, 0, // two chunks
            0, 0, 0, 24, 0, 0, 0, 0, 0, 0, 0,
            1, 0, 0, 26, 0, 0, 0, 0, 0, 0, 0,
            0, 9, // number, maximum
            0, 200,
        ];
        assert_eq!(enc.blocks, blocks);
        assert_eq!(enc.superblocks, superblocks);
    }

    #[test]
    fn find_block_equals_a_plain_scan() {
        let last: Vec<u32> = (0..40).map(|i| 10 * i + 9).collect();
        for blocks in [1, 2, 3, 7, 8, 40] {
            for lo in 0..blocks {
                for start in 0..=last[blocks - 1] {
                    let want = (lo..blocks).find(|&i| last[i] >= start).unwrap();
                    assert_eq!(find_block(lo, blocks, start, |i| last[i]), want);
                }
            }
        }
    }
}
