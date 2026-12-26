//! `pfor128_skip` with the document gaps in Simple16 instead of patched bit-packing.
//!
//! All integers are little-endian. An empty term is 0 bytes at both levels.
//!
//! `blocks` (does not depend on the superblock size):
//! - u32: number of postings; every block holds 128, the last one may be shorter;
//! - one 9-byte skip entry per block: u32 last document, u32 offset of the block's payload in
//!   `blocks`, one byte for the values (width and exception bit, as in `pfor128_skip`);
//! - one payload per block: the gaps minus 1 (counted as in `bp128_skip`) as a Simple16 stream
//!   of their own, then the values as a part of `pfor128_skip`, right after the last word.
//!
//! A Simple16 word is a u32: the top 4 bits choose one of 16 layouts, which split the other 28
//! bits into 1 to 28 slots, the first item lowest. Slots of the last word that have no item are
//! 0. The words are those of `lab::simple::s16_encode`, so a gap minus 1 must be below 2^28.
//!
//! `superblocks`: byte for byte that of `pfor128_skip` and `bp128_skip`.

use bitpacking::{BitPacker, BitPacker4x};

use super::bic_pfor32_sbd_dir::word;
use super::bp128_skip::{BLOCK, Bp128Skip, HEADER, block_len, encode_superblocks, offset};
use super::pfor128_skip::{SPARE, push_part, sum_gaps, sum_gaps_scalar, unpack_part};
use crate::bs1::{Bs1Format, Encoded, Posting};
use crate::lab::simple::s16_encode;

pub struct S16Pfor128Skip;

/// Bytes of one skip entry.
pub(crate) const SKIP: usize = 9;
/// Most items in one Simple16 word.
const SLOTS: usize = 28;
/// Room for the documents of a block and for the empty slots of its last gap word.
pub(crate) type Docs = [u32; BLOCK + SLOTS];
pub(crate) const NO_DOCS: Docs = [0; BLOCK + SLOTS];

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

/// Writes the slots of a word whose layout is A items of WA bits, then B of WB, then C of WC.
/// Everything but `w` is known at compile time, so each layout becomes fixed shifts and masks.
#[inline(always)]
fn slots<
    const A: usize,
    const WA: usize,
    const B: usize,
    const WB: usize,
    const C: usize,
    const WC: usize,
>(
    w: u32,
    out: &mut [u32; SLOTS],
) -> usize {
    for (k, x) in out[..A].iter_mut().enumerate() {
        *x = (w >> (k * WA)) & ((1 << WA) - 1);
    }
    for (k, x) in out[A..A + B].iter_mut().enumerate() {
        *x = (w >> (A * WA + k * WB)) & ((1 << WB) - 1);
    }
    for (k, x) in out[A + B..A + B + C].iter_mut().enumerate() {
        *x = (w >> (A * WA + B * WB + k * WC)) & ((1 << WC) - 1);
    }
    A + B + C
}

/// The same as `s16_decode` for `n <= 128` items, but it always writes whole words: items of
/// `out` from `n` on may be overwritten. Returns the bytes read.
#[inline(always)]
fn unpack_gaps(b: &[u8], n: usize, out: &mut Docs) -> usize {
    debug_assert!(n <= BLOCK);
    let (mut i, mut at) = (0, 0);
    while i < n {
        let w = word(b, at);
        at += 4;
        let o: &mut [u32; SLOTS] = (&mut out[i..i + SLOTS]).try_into().unwrap();
        i += match w >> 28 {
            0 => slots::<28, 1, 0, 0, 0, 0>(w, o),
            1 => slots::<7, 2, 14, 1, 0, 0>(w, o),
            2 => slots::<7, 1, 7, 2, 7, 1>(w, o),
            3 => slots::<14, 1, 7, 2, 0, 0>(w, o),
            4 => slots::<14, 2, 0, 0, 0, 0>(w, o),
            5 => slots::<1, 4, 8, 3, 0, 0>(w, o),
            6 => slots::<1, 3, 4, 4, 3, 3>(w, o),
            7 => slots::<7, 4, 0, 0, 0, 0>(w, o),
            8 => slots::<4, 5, 2, 4, 0, 0>(w, o),
            9 => slots::<2, 4, 4, 5, 0, 0>(w, o),
            10 => slots::<3, 6, 2, 5, 0, 0>(w, o),
            11 => slots::<2, 5, 3, 6, 0, 0>(w, o),
            12 => slots::<4, 7, 0, 0, 0, 0>(w, o),
            13 => slots::<1, 10, 2, 9, 0, 0>(w, o),
            14 => slots::<2, 14, 0, 0, 0, 0>(w, o),
            _ => slots::<1, 28, 0, 0, 0, 0>(w, o),
        };
    }
    at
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
    docs: &mut Docs,
    values: &mut [u32; BLOCK],
) -> usize {
    let at = unpack_gaps(b, len, docs);
    if len == BLOCK {
        sum_gaps(from, docs.first_chunk_mut().unwrap());
    } else {
        sum_gaps_scalar(from, &mut docs[..len]);
    }
    unpack_part(packer, b, at, skip.values, len, values)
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
        s16_encode(&gaps[..block.len()], &mut out);
        let value_code = push_part(&mut out, packer, &values[..block.len()]);
        let entry = &mut out[HEADER + SKIP * number..][..SKIP];
        entry[..4].copy_from_slice(&(next - 1).to_le_bytes());
        entry[4..8].copy_from_slice(&payload);
        entry[8] = value_code;
    }
    out
}

impl Bs1Format for S16Pfor128Skip {
    fn name(&self) -> &'static str {
        "s16_pfor128_skip"
    }

    fn describe(&self) -> &'static str {
        "An ordinary inverted index with blocks of 128 postings: document gaps in Simple16 \
         words, values bit-packed at the cheapest width with the few larger ones stored as \
         exceptions, and a 9-byte skip entry per block; superblock numbers and maxima as in \
         bp128_skip."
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
        let (mut docs, mut values) = (NO_DOCS, [0; BLOCK]);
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
mod tests {
    use super::*;
    use crate::bs1::formats::pfor128_skip::Pfor128Skip;
    use crate::bs1::formats::pfor128_skip::tests::{edge_lists, part_sizes};
    use crate::bs1::superblock_maxima;
    use crate::lab::SplitMix64;
    use crate::lab::simple::s16_decode;

    /// Bits of every slot of the 16 layouts, written out once more by hand.
    const LAYOUTS: [&[u32]; 16] = [
        &[1; 28],
        &[
            2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
        ],
        &[
            1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1,
        ],
        &[
            1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2,
        ],
        &[2; 14],
        &[4, 3, 3, 3, 3, 3, 3, 3, 3],
        &[3, 4, 4, 4, 4, 3, 3, 3],
        &[4; 7],
        &[5, 5, 5, 5, 4, 4],
        &[4, 4, 5, 5, 5, 5],
        &[6, 6, 6, 5, 5],
        &[5, 5, 6, 6, 6],
        &[7; 4],
        &[10, 9, 9],
        &[14; 2],
        &[28],
    ];

    /// Bytes of the Simple16 stream, counted with [`LAYOUTS`].
    fn gap_bytes(mut gaps: &[u32]) -> usize {
        let mut bytes = 0;
        while !gaps.is_empty() {
            let fits = |l: &&&[u32]| gaps.iter().zip(**l).all(|(&x, &w)| x >> w == 0);
            let slots = LAYOUTS.iter().find(fits).unwrap().len();
            gaps = &gaps[slots.min(gaps.len())..];
            bytes += 4;
        }
        bytes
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
            total += 9 + gap_bytes(&gaps) + part_sizes(&values).0;
        }
        total
    }

    #[test]
    fn edge_cases_round_trip_with_the_expected_sizes() {
        let (docs, lists) = edge_lists();
        for p in &lists {
            let same = S16Pfor128Skip.encode(docs, 32, p).blocks;
            assert_eq!(same.len(), expected_length(p));
            for sb in [32, 64, 128] {
                let enc = S16Pfor128Skip.encode(docs, sb, p);
                assert_eq!(enc.blocks, same, "the document level depends on sb");
                assert_eq!(S16Pfor128Skip.decode_blocks(docs, sb, &enc), *p);
                let maxima = S16Pfor128Skip.decode_superblocks(docs, sb, &enc);
                assert_eq!(maxima, superblock_maxima(p, sb));
                let patched = Pfor128Skip.encode(docs, sb, p);
                assert_eq!(enc.superblocks, patched.superblocks);
            }
        }
    }

    #[test]
    fn lists_that_use_each_layout() {
        for (s, layout) in LAYOUTS.iter().enumerate() {
            assert_eq!(layout.iter().sum::<u32>(), 28);
            // Every slot full: no layout before this one can hold these gaps.
            let mut next = 0;
            let mut p = Vec::new();
            for w in *layout {
                let d = next + (1 << w) - 1;
                p.push((d, 7));
                next = d + 1;
            }
            let enc = S16Pfor128Skip.encode(1 << 28, 64, &p);
            // Count, one skip entry, then the only gap word.
            assert_eq!(word(&enc.blocks, 13), (s as u32) << 28 | ((1 << 28) - 1));
            assert_eq!(S16Pfor128Skip.decode_blocks(1 << 28, 64, &enc), p);
        }
    }

    #[test]
    fn words_of_every_layout_with_every_number_of_used_slots() {
        let mut rng = SplitMix64::new(10);
        for (s, layout) in LAYOUTS.iter().enumerate() {
            for _ in 0..50 {
                let w = (s as u32) << 28 | (rng.next_u64() as u32 >> 4);
                let mut rest = w;
                let mut want = Vec::new();
                for bits in *layout {
                    want.push(rest & ((1 << bits) - 1));
                    rest >>= bits;
                }
                for n in 1..=layout.len() {
                    let mut out = [u32::MAX; BLOCK + SLOTS];
                    assert_eq!(unpack_gaps(&w.to_le_bytes(), n, &mut out), 4);
                    assert_eq!(out[..n], want[..n]);
                }
            }
        }
    }

    #[test]
    fn gap_decoder_equals_s16_decode() {
        let mut rng = SplitMix64::new(16);
        for n in (1..=BLOCK).chain([BLOCK; 200]) {
            // Any 32 bits are a valid word; 128 words are enough for every layout.
            let bytes: Vec<u8> = (0..BLOCK)
                .flat_map(|_| (rng.next_u64() as u32).to_le_bytes())
                .collect();
            let (mut a, mut b) = ([1; BLOCK + SLOTS], [2; BLOCK + SLOTS]);
            assert_eq!(
                unpack_gaps(&bytes, n, &mut a),
                s16_decode(&bytes, n, &mut b)
            );
            assert_eq!(a[..n], b[..n]);
        }
        // The longest overhang: one item is missing when a word of 28 slots starts.
        let mut items = [0; BLOCK];
        items[..127].fill((1 << 28) - 1);
        let mut bytes = vec![];
        s16_encode(&items, &mut bytes);
        assert_eq!(bytes[127 * 4..], [0; 4]);
        let mut out = [u32::MAX; BLOCK + SLOTS];
        assert_eq!(unpack_gaps(&bytes, BLOCK, &mut out), 128 * 4);
        assert_eq!(out[..BLOCK], items);
    }

    #[test]
    fn hand_written_bytes() {
        // Gaps minus 1: seven zeros and 1000. Values: seven ones and 255.
        let mut p: Vec<Posting> = (0..7).map(|d| (d, 1)).collect();
        p.push((1007, 255));
        #[rustfmt::skip]
        let blocks = [
            8, 0, 0, 0, // postings
            0xEF, 0x03, 0, 0, 13, 0, 0, 0, 0x81, // last document, offset, value width 1
            0, 0, 0, 0x70, // layout 7: seven items of 4 bits
            0xE8, 0x03, 0, 0xD0, // layout 13: 1000 in 10 bits, two empty slots
            0xFF, 1, 7, 7, 127, // eight 1 bits; one exception of 7 bits at place 7: 255 >> 1
        ];
        assert_eq!(S16Pfor128Skip.encode(2000, 64, &p).blocks, blocks);
    }
}
