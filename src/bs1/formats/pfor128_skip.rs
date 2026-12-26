//! A compressed inverted index with PATCHED blocks of 128 postings and one skip entry per
//! block: `bp128_skip`, except that a few large items no longer widen their whole block.
//!
//! All integers are little-endian. An empty term is 0 bytes at both levels.
//!
//! `blocks` (does not depend on the superblock size):
//! - u32: number of postings; every block holds 128, the last one may be shorter;
//! - one 10-byte skip entry per block: u32 last document, u32 offset of the block's payload
//!   in `blocks`, one byte for the gaps, one byte for the values. The low 5 bits of such a
//!   byte are the packing width b; the top bit says "this part has exceptions";
//! - one payload per block: the gaps minus 1 (counted as in `bp128_skip`), then the values.
//!
//! Each of these two parts is:
//! - the low b bits of all its items. Full blocks use the layout of `bitpacking::BitPacker4x`,
//!   a short block is a plain bit stream, least significant bit first, filled up to a byte;
//! - only if the top bit is set: u8 e = number of exceptions (items that need more than b
//!   bits), u8 h = bits of the largest `item >> b`, e bytes with their places in rising
//!   order, and the e numbers `item >> b` as a bit stream of h bits each.
//!
//! The encoder takes the b that gives the fewest bytes, and the larger one on a tie.
//!
//! `superblocks`: byte for byte that of `bp128_skip`.

use bitpacking::{BitPacker, BitPacker4x};

use super::bic_pfor32_sbd_dir::word;
use super::bp128_skip::{
    BLOCK, Bp128Skip, HEADER, SKIP, block_len, encode_superblocks, offset, push_stream,
};
use crate::bs1::{Bs1Format, Encoded, Posting};

pub struct Pfor128Skip;

/// Top bit of a part's byte in the skip entry: exceptions follow the packed items.
const PATCHED: u8 = 0x80;
/// The low 5 bits of that byte: the packing width.
const WIDTH: u8 = 31;
/// Bytes that must follow a payload in memory, so that every 8-byte load stays inside.
pub(crate) const SPARE: usize = 8;

pub(crate) struct Skip {
    pub(crate) last: u32,
    pub(crate) payload: usize,
    gaps: u8,
    values: u8,
}

impl Skip {
    #[inline(always)]
    pub(crate) fn parse(e: &[u8]) -> Self {
        Self {
            last: word(e, 0),
            payload: word(e, 4) as usize,
            gaps: e[8],
            values: e[9],
        }
    }
}

/// `width` (at most 32) bits from bit `bit` on, with one unaligned 8-byte load and a mask.
#[inline(always)]
fn bits(b: &[u8], bit: usize, width: usize) -> u32 {
    let load = u64::from_le_bytes(b[bit / 8..bit / 8 + 8].try_into().unwrap());
    ((load >> (bit % 8)) & ((1 << width) - 1)) as u32
}

/// Decodes the part that starts at `b[at]` into the first `len` items of `out` and returns
/// where it ends.
#[inline(always)]
pub(crate) fn unpack_part(
    packer: BitPacker4x,
    b: &[u8],
    at: usize,
    code: u8,
    len: usize,
    out: &mut [u32; BLOCK],
) -> usize {
    let width = usize::from(code & WIDTH);
    let end = at + (len * width).div_ceil(8);
    if len == BLOCK {
        packer.decompress(&b[at..end], out, width as u8);
    } else {
        for (i, x) in out[..len].iter_mut().enumerate() {
            *x = bits(b, 8 * at + i * width, width);
        }
    }
    if code & PATCHED == 0 {
        return end;
    }
    let (e, h) = (usize::from(b[end]), usize::from(b[end + 1]));
    let high = end + 2 + e;
    for (i, &place) in b[end + 2..high].iter().enumerate() {
        // Places are below 128; the remainder only saves the bounds check.
        out[usize::from(place) % BLOCK] |= bits(b, 8 * high + i * h, h) << width;
    }
    high + (e * h).div_ceil(8)
}

/// Turns the gaps minus 1 of a full block into documents. `from` as in [`unpack_block`].
#[inline(always)]
pub(crate) fn sum_gaps(from: u32, gaps: &mut [u32; BLOCK]) {
    #[cfg(target_arch = "x86_64")]
    {
        // Four at a time, with SSE2, which every x86-64 CPU has.
        use std::arch::x86_64::*;
        // SAFETY: SSE2 is part of x86-64; each group is 16 bytes and needs no alignment.
        unsafe {
            let one = _mm_set1_epi32(1);
            // The document before, in all four places; -1 stands for "none".
            let mut before = _mm_set1_epi32(from.wrapping_sub(1) as i32);
            for four in gaps.as_chunks_mut::<4>().0 {
                let at: *mut __m128i = four.as_mut_ptr().cast();
                let x = _mm_add_epi32(_mm_loadu_si128(at), one);
                // Running sums: add the vector moved by one item, then by two.
                let x = _mm_add_epi32(x, _mm_slli_si128::<4>(x));
                let x = _mm_add_epi32(x, _mm_slli_si128::<8>(x));
                let x = _mm_add_epi32(x, before);
                before = _mm_shuffle_epi32::<0xff>(x);
                _mm_storeu_si128(at, x);
            }
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    sum_gaps_scalar(from, gaps);
}

#[inline(always)]
pub(crate) fn sum_gaps_scalar(from: u32, gaps: &mut [u32]) {
    let mut next = from;
    for d in gaps {
        *d += next;
        next = *d + 1;
    }
}

/// Decodes a block of `len` postings into the first `len` items of `docs` and `values`, and
/// returns the length of its payload. `b` is the payload and at least [`SPARE`] more bytes
/// (of any content). `from` is the lowest document the block could hold: 0 for the first
/// block, else one more than the last document of the block before.
#[inline]
pub(crate) fn unpack_block(
    packer: BitPacker4x,
    b: &[u8],
    skip: &Skip,
    from: u32,
    len: usize,
    docs: &mut [u32; BLOCK],
    values: &mut [u32; BLOCK],
) -> usize {
    let at = unpack_part(packer, b, 0, skip.gaps, len, docs);
    // Only now, because an exception moves every document after it.
    if len == BLOCK {
        sum_gaps(from, docs);
    } else {
        sum_gaps_scalar(from, &mut docs[..len]);
    }
    unpack_part(packer, b, at, skip.values, len, values)
}

/// Appends one part and returns its byte for the skip entry.
pub(crate) fn push_part(out: &mut Vec<u8>, packer: BitPacker4x, items: &[u32]) -> u8 {
    // How many items need exactly 0, 1, ..., 32 bits. This gives the size at every width
    // without packing anything.
    let mut needing = [0usize; 33];
    for x in items {
        needing[32 - x.leading_zeros() as usize] += 1;
    }
    let widest = needing.iter().rposition(|&n| n > 0).unwrap();
    let (mut width, mut best) = (0, usize::MAX);
    let mut exceptions = items.len();
    // 5 bits hold widths up to 31; an item of 32 bits would become an exception.
    let last = widest.min(usize::from(WIDTH));
    for (b, n) in needing[..=last].iter().enumerate() {
        exceptions -= n;
        let mut size = (items.len() * b).div_ceil(8);
        if exceptions > 0 {
            size += 2 + exceptions + (exceptions * (widest - b)).div_ceil(8);
        }
        if size <= best {
            (width, best) = (b, size);
        }
    }

    let mut low = [0u32; BLOCK];
    for (l, x) in low.iter_mut().zip(items) {
        *l = x & ((1 << width) - 1);
    }
    if items.len() == BLOCK {
        let mut packed = [0u8; 4 * BLOCK];
        let n = packer.compress(&low, &mut packed, width as u8);
        out.extend_from_slice(&packed[..n]);
    } else {
        push_stream(out, &low[..items.len()], width as u8);
    }
    let high = |i: &usize| items[*i] >> width;
    let places: Vec<usize> = (0..items.len()).filter(|i| high(i) > 0).collect();
    if places.is_empty() {
        return width as u8;
    }
    let h = (widest - width) as u8;
    out.extend([places.len() as u8, h]);
    out.extend(places.iter().map(|&i| i as u8));
    push_stream(out, &places.iter().map(high).collect::<Vec<_>>(), h);
    width as u8 | PATCHED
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
        let gap_code = push_part(&mut out, packer, &gaps[..block.len()]);
        let value_code = push_part(&mut out, packer, &values[..block.len()]);
        let entry = &mut out[HEADER + SKIP * number..][..SKIP];
        entry[..4].copy_from_slice(&(next - 1).to_le_bytes());
        entry[4..8].copy_from_slice(&payload);
        entry[8] = gap_code;
        entry[9] = value_code;
    }
    out
}

impl Bs1Format for Pfor128Skip {
    fn name(&self) -> &'static str {
        "pfor128_skip"
    }

    fn describe(&self) -> &'static str {
        "An ordinary inverted index with patched blocks: 128 document gaps and values, each \
         bit-packed at the cheapest width with the few larger ones stored as exceptions, and a \
         10-byte skip entry per block; superblock numbers and maxima as in bp128_skip."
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
        let packer = BitPacker4x::new();
        let (mut docs, mut values) = ([0; BLOCK], [0; BLOCK]);
        let mut out = Vec::with_capacity(count);
        let mut from = 0;
        for number in 0..count.div_ceil(BLOCK) {
            let skip = Skip::parse(&b[HEADER + SKIP * number..][..SKIP]);
            let len = block_len(count, number);
            let payload = &b[skip.payload..];
            unpack_block(packer, payload, &skip, from, len, &mut docs, &mut values);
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
pub(crate) mod tests {
    use super::*;
    use crate::bs1::formats::bp128_skip;
    use crate::bs1::superblock_maxima;

    /// The lists of `bp128_skip` (1, 127, 128, 129 and 256 postings, document 0, the last
    /// document, 128 consecutive documents, a superblock over two blocks) and lists with
    /// exceptions.
    pub(crate) fn edge_lists() -> (u32, Vec<Vec<Posting>>) {
        let (docs, mut lists) = bp128_skip::tests::edge_lists();
        for n in [128, 100, 300] {
            // One gap over a million among gaps of 1, at the first, a middle and the last
            // place of a block, and one value 255 among values of 1 at the same place.
            for place in [0, 50, n.min(128) - 1] {
                let shift = |i| if i < place { i } else { i + 1_200_000 };
                let value = |i| if i == place { 255 } else { 1 };
                lists.push((0..n).map(|i| (shift(i), value(i))).collect());
            }
            // Exceptions of several sizes, the first and the last place among them.
            let mut d = 0;
            let mut list = Vec::new();
            for i in 0..n {
                let large = i % 127 == 0 || i % 31 == 5 || i == n - 1;
                d += if large { 3_000 + 97 * i } else { 1 + i % 3 };
                list.push((d, if large { 200 + (i % 50) as u8 } else { 3 }));
            }
            lists.push(list);
        }
        (docs, lists)
    }

    fn width(x: u32) -> usize {
        (0..=32).find(|&w| u64::from(x) < 1 << w).unwrap()
    }

    /// Smallest size of a part and its size without exceptions, by trying every width.
    pub(crate) fn part_sizes(items: &[u32]) -> (usize, usize) {
        let widest = width(*items.iter().max().unwrap());
        let sizes = (0..=widest).map(|b| {
            let e = items.iter().filter(|&&x| width(x) > b).count();
            let patches = 2 + e + (e * (widest - b)).div_ceil(8);
            (items.len() * b).div_ceil(8) + if e > 0 { patches } else { 0 }
        });
        (sizes.min().unwrap(), (items.len() * widest).div_ceil(8))
    }

    /// Length of `blocks`, computed from the postings alone.
    fn expected_length(p: &[Posting]) -> usize {
        let mut total = if p.is_empty() { 0 } else { 4 };
        let mut next = 0;
        for block in p.chunks(128) {
            let (mut gaps, mut values) = (vec![], vec![]);
            for &(d, v) in block {
                gaps.push(d - next);
                values.push(u32::from(v));
                next = d + 1;
            }
            total += 10;
            for part in [gaps, values] {
                let (best, plain) = part_sizes(&part);
                assert!(best <= plain);
                total += best;
            }
        }
        total
    }

    #[test]
    fn edge_cases_round_trip_with_the_expected_sizes() {
        let (docs, lists) = edge_lists();
        let mut smaller = 0;
        for p in &lists {
            let same = Pfor128Skip.encode(docs, 32, p).blocks;
            assert_eq!(same.len(), expected_length(p));
            for sb in [32, 64, 128] {
                let enc = Pfor128Skip.encode(docs, sb, p);
                assert_eq!(enc.blocks, same, "the document level depends on sb");
                assert_eq!(Pfor128Skip.decode_blocks(docs, sb, &enc), *p);
                let maxima = Pfor128Skip.decode_superblocks(docs, sb, &enc);
                assert_eq!(maxima, superblock_maxima(p, sb));
                let plain = Bp128Skip.encode(docs, sb, p);
                assert_eq!(enc.superblocks, plain.superblocks);
                assert!(enc.blocks.len() <= plain.blocks.len());
                smaller += usize::from(enc.blocks.len() < plain.blocks.len());
            }
        }
        assert!(smaller >= 3 * 12, "the lists with exceptions got smaller");
    }

    /// Packs one part and unpacks it over old contents; returns its byte and its length.
    fn check_part(items: &[u32]) -> (u8, usize) {
        let packer = BitPacker4x::new();
        let mut bytes = vec![];
        let code = push_part(&mut bytes, packer, items);
        let n = bytes.len();
        // Whatever follows a part must not matter.
        bytes.extend([0xff; SPARE]);
        let mut out = [u32::MAX; BLOCK];
        assert_eq!(
            unpack_part(packer, &bytes, 0, code, items.len(), &mut out),
            n
        );
        assert_eq!(out[..items.len()], *items);
        (code, n)
    }

    #[test]
    fn parts_at_every_width_and_length() {
        for len in [1, 2, 63, 127, 128] {
            for w in 0..=32u32 {
                let largest = ((1u64 << w) - 1) as u32;
                // All items large, then one among zeros at the first and at the last place.
                check_part(&vec![largest; len]);
                for place in [0, len - 1] {
                    let mut items = vec![0; len];
                    items[place] = largest;
                    let (_, n) = check_part(&items);
                    if w < 32 {
                        assert_eq!(n, part_sizes(&items).0);
                    }
                }
            }
        }
    }

    #[test]
    fn exceptions_cost_what_they_should() {
        // Nothing to store at all.
        assert_eq!(check_part(&[0; 128]), (0, 0));
        // e, h, two places and two numbers of 21 bits.
        let mut items = [0; 128];
        items[0] = 1 << 20;
        items[127] = (1 << 20) + 5;
        assert_eq!(check_part(&items), (PATCHED, 2 + 2 + 6));
        // 128 items of 1 bit; e, h, one place, 7 bits.
        let mut items = [1; 128];
        items[77] = 255;
        assert_eq!(check_part(&items), (PATCHED | 1, 16 + 2 + 1 + 1));
    }

    #[test]
    fn hand_written_bytes() {
        // Gaps minus 1: seven zeros and 1000. Values: seven ones and 255.
        let mut p: Vec<Posting> = (0..7).map(|d| (d, 1)).collect();
        p.push((1007, 255));
        #[rustfmt::skip]
        let blocks = [
            8, 0, 0, 0, // postings
            0xEF, 0x03, 0, 0, 14, 0, 0, 0, 0x80, 0x81, // last document, offset, widths 0 and 1
            1, 10, 7, 0xE8, 0x03, // one exception of 10 bits at place 7: 1000
            0xFF, 1, 7, 7, 127, // eight 1 bits; one exception of 7 bits at place 7: 255 >> 1
        ];
        assert_eq!(Pfor128Skip.encode(2000, 64, &p).blocks, blocks);

        // Gaps minus 1 = 0, 2, 8219 take 6 bytes at 2 bits with an exception and at 14 bits
        // without: the larger width wins.
        let enc = Pfor128Skip.encode(10_000, 32, &[(0, 5), (3, 9), (8223, 200)]);
        assert_eq!(enc.blocks[12..14], [14, 8]);
    }

    #[test]
    fn both_sums_agree() {
        let gaps: [u32; BLOCK] = std::array::from_fn(|i| (i * i % 91) as u32);
        for from in [0, 1, 8_000_000] {
            let (mut a, mut b) = (gaps, gaps);
            sum_gaps(from, &mut a);
            sum_gaps_scalar(from, &mut b);
            assert_eq!(a, b);
        }
    }
}
