//! `alt_dense_sparse` with the sparse postings bit-packed; dense stretches stay plain bytes.
//!
//! In the style of the method-family-6 one-line description (not a reproduction of any paper).
//! All integers are little-endian. A "slot" is a position inside a region of 65,536 ids
//! (document ids at the block level, superblock numbers at the superblock level).
//!
//! ```text
//! row (empty list: 0 bytes)
//!   u16 number of nonempty regions
//!   per region, 10 bytes: u16 region number, u32 body offset from row start,
//!                         u16 P (dense stretches), u16 T (sparse postings after the last one)
//!   per region, the body:
//!     P headers of 6 bytes: u16 sparse postings since the previous stretch,
//!                           u16 first slot, u16 length - 1
//!     one header byte per chunk of 32 sparse postings (the last chunk may be shorter):
//!         low 5 bits = gap width g (0..=16), high 3 bits = value width - 1 (width 1..=8)
//!     one bit stream (least significant bit first), chunk after chunk: the chunk's gaps at
//!         g bits each, then its values at the value width; padded to a byte at the end
//!     all dense bytes, stretch after stretch (0 = absent slot)
//! ```
//!
//! gap = slot - previous sparse slot - 1 (the region's first sparse posting: its slot).
//! Gaps run across dense stretches. The number of sparse postings is T plus the headers'
//! "before" counts, and the stream length follows from the chunk headers.
//!
//! The split between dense and sparse uses a fixed price of 2 bytes per sparse posting. The
//! true price depends on the chunk, so the split is a rule of thumb, not an exact minimum.
use super::alt_dense_sparse::{ENTRY, HEADER, arrange, encode_table, split, u16_at};
use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};

pub struct AltDensePackedSparse;

impl Bs1Format for AltDensePackedSparse {
    fn name(&self) -> &'static str {
        "alt_dense_packed_sparse"
    }
    fn describe(&self) -> &'static str {
        "A table of 65,536-slot regions, each alternating one-byte-per-slot dense stretches with sparse postings whose slot gaps and values are bit-packed in chunks of 32."
    }
    fn encode(&self, _: u32, sb: u32, postings: &[Posting]) -> Encoded {
        Encoded {
            blocks: encode_table(postings, encode_region),
            superblocks: encode_table(&superblock_maxima(postings, sb), encode_region),
        }
    }
    fn decode_blocks(&self, _: u32, _: u32, enc: &Encoded) -> Vec<Posting> {
        decode_row(&enc.blocks)
    }
    fn decode_superblocks(&self, _: u32, _: u32, enc: &Encoded) -> Vec<Posting> {
        decode_row(&enc.superblocks)
    }
}

/// Sparse postings per chunk.
const CHUNK: usize = 32;
/// Price of one sparse posting, in bytes, used to choose the split.
pub(super) const PRICE: u64 = 2;

/// Number of bits needed to write `x` (0 for 0).
pub(super) fn width(x: u32) -> u32 {
    u32::BITS - x.leading_zeros()
}

/// Appends values of up to 16 bits to a byte vector, least significant bit first.
#[derive(Default)]
pub(super) struct BitWriter {
    out: Vec<u8>,
    /// Bits not yet written out (always fewer than 8 between calls).
    pending: u32,
    count: u32,
}

impl BitWriter {
    pub(super) fn put(&mut self, value: u32, bits: u32) {
        self.pending |= value << self.count;
        self.count += bits;
        while self.count >= 8 {
            self.out.push(self.pending as u8);
            self.pending >>= 8;
            self.count -= 8;
        }
    }

    /// Pads the last byte with zeros and returns the bytes.
    pub(super) fn finish(mut self) -> Vec<u8> {
        if self.count > 0 {
            self.out.push(self.pending as u8);
        }
        self.out
    }
}

/// Reads `bits` (at most 16) starting at bit number `at`.
pub(super) fn get(stream: &[u8], at: usize, bits: u32) -> u32 {
    // 16 bits starting at any position in a byte span at most 3 bytes.
    let mut word = 0u32;
    for (i, &byte) in stream.iter().skip(at / 8).take(3).enumerate() {
        word |= u32::from(byte) << (8 * i);
    }
    (word >> (at % 8)) & ((1 << bits) - 1)
}

/// (chunk header bytes, bit stream) of one region's sparse postings.
fn pack(sparse: &[(u16, u8)]) -> (Vec<u8>, Vec<u8>) {
    let mut headers = Vec::new();
    let mut bits = BitWriter::default();
    let mut next = 0; // smallest slot the next sparse posting could have
    for chunk in sparse.chunks(CHUNK) {
        let mut gaps = [0u32; CHUNK];
        for (gap, &(slot, _)) in gaps.iter_mut().zip(chunk) {
            *gap = u32::from(slot) - next;
            next = u32::from(slot) + 1;
        }
        let gaps = &gaps[..chunk.len()];
        let gap_bits = width(gaps.iter().copied().max().unwrap());
        // Values are nonzero, so this is at least 1.
        let value_bits = width(chunk.iter().map(|p| u32::from(p.1)).max().unwrap());
        headers.push((gap_bits | (value_bits - 1) << 5) as u8);
        for &gap in gaps {
            bits.put(gap, gap_bits);
        }
        for &(_, value) in chunk {
            bits.put(u32::from(value), value_bits);
        }
    }
    (headers, bits.finish())
}

/// (gap width, value width) from a chunk header byte.
pub(super) fn widths(header: u8) -> (u32, u32) {
    (u32::from(header & 31), u32::from(header >> 5) + 1)
}

/// One region's body plus its (P, T) counts.
fn encode_region(region: &[Posting]) -> (Vec<u8>, u16, u16) {
    let (_, kinds) = split(region, PRICE);
    let a = arrange(region, kinds);
    let (chunk_headers, stream) = pack(&a.sparse);
    let mut body = a.header_bytes();
    body.extend_from_slice(&chunk_headers);
    body.extend_from_slice(&stream);
    body.extend_from_slice(&a.dense);
    // An all-sparse region costs at most one dense stretch, so it has about 32,771 postings
    // at most and T fits.
    (
        body,
        u16::try_from(a.stretches.len()).unwrap(),
        u16::try_from(a.tail).unwrap(),
    )
}

fn decode_row(row: &[u8]) -> Vec<Posting> {
    let mut out = Vec::new();
    if row.is_empty() {
        return out;
    }
    let count = usize::from(u16_at(row, 0));
    for entry in row[2..2 + ENTRY * count].as_chunks::<ENTRY>().0 {
        let origin = u32::from(u16_at(entry, 0)) << 16;
        let offset = u32::from_le_bytes([entry[2], entry[3], entry[4], entry[5]]) as usize;
        let p = usize::from(u16_at(entry, 6));
        let t = usize::from(u16_at(entry, 8));
        let (headers, rest) = row[offset..].split_at(HEADER as usize * p);
        let headers = headers.as_chunks::<6>().0;
        let sparse = t + headers
            .iter()
            .map(|h| usize::from(u16_at(h, 0)))
            .sum::<usize>();
        let (chunk_headers, rest) = rest.split_at(sparse.div_ceil(CHUNK));
        // Length of chunk number `c`.
        let len = |c: usize| CHUNK.min(sparse - c * CHUNK);
        let stream_bits: usize = chunk_headers
            .iter()
            .enumerate()
            .map(|(c, &h)| {
                let (gap_bits, value_bits) = widths(h);
                len(c) * (gap_bits + value_bits) as usize
            })
            .sum();
        let (stream, mut dense) = rest.split_at(stream_bits.div_ceil(8));

        // Unpack all sparse postings of the region, in slot order.
        let mut pairs = Vec::with_capacity(sparse);
        let (mut at, mut next) = (0, origin);
        for (c, &h) in chunk_headers.iter().enumerate() {
            let (gap_bits, value_bits) = widths(h);
            let values_at = at + len(c) * gap_bits as usize;
            for i in 0..len(c) {
                let id = next + get(stream, at + i * gap_bits as usize, gap_bits);
                let value = get(stream, values_at + i * value_bits as usize, value_bits);
                pairs.push((id, value as u8));
                next = id + 1;
            }
            at = values_at + len(c) * value_bits as usize;
        }

        let mut pairs = pairs.into_iter();
        for h in headers {
            out.extend(pairs.by_ref().take(usize::from(u16_at(h, 0))));
            let first = origin + u32::from(u16_at(h, 2));
            let (bytes, after) = dense.split_at(usize::from(u16_at(h, 4)) + 1);
            dense = after;
            for (i, &value) in bytes.iter().enumerate() {
                if value != 0 {
                    out.push((first + i as u32, value));
                }
            }
        }
        out.extend(pairs);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Count, one table entry.
    const ONE_REGION: usize = 2 + ENTRY;

    fn check_row(p: &[Posting]) -> Vec<u8> {
        let row = encode_table(p, encode_region);
        assert_eq!(decode_row(&row), p);
        row
    }

    fn check_format(p: &[Posting]) {
        check_row(p);
        for sb in [32, 64, 128] {
            let enc = AltDensePackedSparse.encode(200_000, sb, p);
            assert_eq!(AltDensePackedSparse.decode_blocks(200_000, sb, &enc), p);
            assert_eq!(
                AltDensePackedSparse.decode_superblocks(200_000, sb, &enc),
                superblock_maxima(p, sb)
            );
        }
    }

    fn random(len: u32, percent: u32, mut seed: u32) -> Vec<Posting> {
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 16
        };
        let mut p = Vec::new();
        for d in 0..len {
            if next() % 100 < percent {
                p.push((d, (next() % 255 + 1) as u8));
            }
        }
        p
    }

    #[test]
    fn empty_and_single_at_both_ends() {
        assert!(check_row(&[]).is_empty());
        // Slot 0: g = 0, value 1 is 1 bit: header byte and 1 stream byte.
        let row = check_row(&[(0, 1)]);
        assert_eq!(row[ONE_REGION..], [0, 1]);
        // Slot 65,535: g = 16, value width 8: header byte 16 | 7 << 5, then 3 bytes.
        let row = check_row(&[(65_535, 255)]);
        assert_eq!(row[ONE_REGION..], [240, 0xff, 0xff, 0xff]);
        check_format(&[(8_841_822, 9)]);
    }

    #[test]
    fn exact_layout() {
        // One sparse posting, a dense stretch 100..=109 with a hole, one more sparse posting.
        let mut p = vec![(3, 7)];
        p.extend([100, 101, 102, 104, 105, 106, 107, 108, 109].map(|d| (d, d as u8)));
        p.push((900, 8));
        let row = check_row(&p);
        let mut want = vec![1, 0, 0, 0, 12, 0, 0, 0, 1, 0, 1, 0];
        want.extend([1, 0, 100, 0, 9, 0]); // stretch header
        want.push(10 | 3 << 5); // gaps 3 and 896 need 10 bits, values 7 and 8 need 4
        want.extend([0x03, 0x00, 0x7e, 0x08]); // 3, 896, 7, 8 from the lowest bit up
        want.extend([100, 101, 102, 0, 104, 105, 106, 107, 108, 109]); // dense bytes
        assert_eq!(row, want);
    }

    #[test]
    fn full_region() {
        let p: Vec<_> = (0..65_536).map(|d| (d, (d % 255 + 1) as u8)).collect();
        assert_eq!(check_row(&p).len(), ONE_REGION + 6 + 65_536);
    }

    #[test]
    fn stretch_crosses_region_boundary() {
        let p: Vec<_> = (65_500..65_600).map(|d| (d, 5)).collect();
        let row = check_row(&p);
        assert_eq!(u16_at(&row, 0), 2);
        assert_eq!(row.len(), 2 + 2 * ENTRY + 2 * 6 + 100);
        check_format(&p);
    }

    #[test]
    fn chunk_boundaries() {
        for n in [1, 31, 32, 33, 64] {
            // Isolated postings, all sparse: every gap is 99 (7 bits; the first is 0).
            let p: Vec<_> = (0..n).map(|i| (i * 100, 3)).collect();
            let row = check_row(&p);
            let n = n as usize;
            // A chunk holding only slot 0 has g = 0.
            let bits = if n == 1 { 2 } else { n * (7 + 2) };
            assert_eq!(row.len(), ONE_REGION + n.div_ceil(32) + bits.div_ceil(8));
        }
    }

    #[test]
    fn zero_and_full_gap_widths() {
        // Three postings in a row: every gap is 0; values 1, 2, 3 at 2 bits.
        let row = check_row(&[(0, 1), (1, 2), (2, 3)]);
        assert_eq!(row[ONE_REGION..], [1 << 5, 0b11_10_01]);
        // A whole chunk of consecutive postings after one with g = 16 in the first chunk.
        let mut p = vec![(65_000, 200)];
        p.extend((65_001..65_032).map(|d| (d, 1)));
        p.extend([(65_100, 1), (65_101, 1)]);
        check_row(&p);
    }

    #[test]
    fn dense_stretches_inside_one_chunk() {
        let mut p = Vec::new();
        for k in 0..10u32 {
            p.push((k * 1000, 2));
            p.extend((0..40).map(|i| (k * 1000 + 300 + i, 1 + (i % 9) as u8)));
        }
        let row = check_row(&p);
        assert_eq!((u16_at(&row, 8), u16_at(&row, 10)), (10, 0)); // 10 stretches, 10 sparse
        check_format(&p);
    }

    #[test]
    fn random_densities() {
        for percent in [1, 33, 50, 90] {
            for seed in [1, 2, 3] {
                check_format(&random(200_000, percent, seed));
            }
        }
    }
}
