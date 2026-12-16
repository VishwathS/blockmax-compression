//! BIC positions and derived superblocks, with patched 32-value block chunks.

use super::bic_vpack32_sbd::{BicVpack32Sbd, Reader, positions, write_positions};
use super::pef_vpack32;
use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};

pub struct BicPfor32Sbd;
const CHUNK: usize = 32;

fn header(chunk: &[Posting]) -> u8 {
    let mut counts = [0usize; 9];
    for &(_, v) in chunk {
        counts[8 - v.leading_zeros() as usize] += 1;
    }
    // Descend so equal costs retain the wider frame. Once the exception
    // count exceeds a nibble, every narrower frame is also invalid.
    let mut exceptions = 0;
    let mut best = 8;
    let mut cost = chunk.len() * 8;
    for b in (0..8).rev() {
        exceptions += counts[b + 1];
        if exceptions > 15 {
            break;
        }
        let bits = chunk.len() * b + exceptions * (13 - b);
        if bits < cost {
            cost = bits;
            best = ((exceptions << 4) | b) as u8;
        }
    }
    best
}

pub(super) fn write_values(list: &[Posting], out: &mut Vec<u8>) {
    let start = out.len();
    out.resize(start + list.chunks(CHUNK).len(), 0);
    out.reserve(list.len());
    // Carry up to seven leftover bits across chunk boundaries.
    let mut pending = 0u16;
    let mut bits = 0;
    for (i, chunk) in list.chunks(CHUNK).enumerate() {
        let h = header(chunk);
        out[start + i] = h;
        let b = h & 15;
        let mut push = |v: u8, width: u8| {
            pending |= (u16::from(v) & ((1 << width) - 1)) << bits;
            bits += width;
            if bits >= 8 {
                out.push(pending as u8);
                pending >>= 8;
                bits -= 8;
            }
        };
        for &(_, v) in chunk {
            push(v, b);
        }
        if h >> 4 != 0 {
            for (j, &(_, v)) in chunk.iter().enumerate() {
                let high = v >> b;
                if high != 0 {
                    push(j as u8, 5);
                    push(high, 8 - b);
                }
            }
        }
    }
    if bits != 0 {
        out.push(pending as u8);
    }
}

pub(super) fn read_values(docs: &[u32], values: &[u8]) -> Vec<Posting> {
    let (headers, payload) = values.split_at(docs.len().div_ceil(CHUNK));
    let mut bits = Reader::new(payload);
    let mut out = Vec::with_capacity(docs.len());
    for (&h, chunk) in headers.iter().zip(docs.chunks(CHUNK)) {
        let start = out.len();
        let b = usize::from(h & 15);
        for &doc in chunk {
            out.push((doc, bits.read(b) as u8));
        }
        for _ in 0..(h >> 4) {
            let j = bits.read(5) as usize;
            out[start + j].1 |= (bits.read(8 - b) << b) as u8;
        }
    }
    out
}

impl Bs1Format for BicPfor32Sbd {
    fn name(&self) -> &'static str {
        "bic_pfor32_sbd"
    }

    fn describe(&self) -> &'static str {
        "BIC positions in groups of 128 determine occupied superblocks. Chunks of 32 use patched block values and max-width superblock maxima."
    }

    fn encode(&self, _docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        let mut blocks = write_positions(postings);
        write_values(postings, &mut blocks);
        let mut superblocks = Vec::new();
        pef_vpack32::write_values(&superblock_maxima(postings, sb), &mut superblocks);
        Encoded {
            blocks,
            superblocks,
        }
    }

    fn decode_blocks(&self, _docs: u32, _sb: u32, enc: &Encoded) -> Vec<Posting> {
        let (docs, values) = positions(&enc.blocks);
        read_values(&docs, values)
    }

    fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        BicVpack32Sbd.decode_superblocks(docs, sb, enc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOCS: u32 = 16387;

    fn check(list: &[Posting]) {
        let reference = BicPfor32Sbd.encode(DOCS, 32, list);
        for sb in [32, 64, 128] {
            let enc = BicPfor32Sbd.encode(DOCS, sb, list);
            let base = BicVpack32Sbd.encode(DOCS, sb, list);
            let prefix = |bytes: &[u8]| bytes.len() - positions(bytes).1.len();
            assert_eq!(
                &enc.blocks[..prefix(&enc.blocks)],
                &base.blocks[..prefix(&base.blocks)]
            );
            assert_eq!(enc.blocks, reference.blocks);
            assert_eq!(enc.superblocks, base.superblocks);
            assert_eq!(BicPfor32Sbd.decode_blocks(DOCS, sb, &enc), list);
            assert_eq!(
                BicPfor32Sbd.decode_superblocks(DOCS, sb, &enc),
                superblock_maxima(list, sb)
            );
        }
    }

    #[test]
    fn empty_single_dense_and_strided() {
        check(&[]);
        check(&[(DOCS - 1, 255)]);
        check(&(0..300).map(|d| (d, 7)).collect::<Vec<_>>());
        check(
            &(0..DOCS)
                .step_by(37)
                .map(|d| (d, (d % 255 + 1) as u8))
                .collect::<Vec<_>>(),
        );
    }

    #[test]
    fn random_postings() {
        let mut seed = 17u32;
        let mut list = Vec::new();
        for d in 0..DOCS {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            if seed >> 28 < 3 {
                list.push((d, (seed % 255 + 1) as u8));
            }
        }
        check(&list);
    }

    fn pack(values: &[u8]) -> Vec<u8> {
        let list: Vec<_> = (0..).zip(values.iter().copied()).collect();
        check(&list);
        let mut bytes = Vec::new();
        write_values(&list, &mut bytes);
        bytes
    }

    #[test]
    fn widths_cap_and_tie() {
        let mut values = [3; 32];
        values[31] = 200;
        // Last low pair is zero, then index 31 and high part 50.
        assert_eq!(
            pack(&values),
            [0x12, 255, 255, 255, 255, 255, 255, 255, 63, 95, 6]
        );
        assert_eq!(pack(&[255; 32])[0], 8);
        values[..16].fill(1);
        values[16..].fill(255);
        assert_eq!(pack(&values)[0], 8);
        // 11 * 2 + 11 == 11 * 3.
        let mut tie = [3; 11];
        tie[0] = 4;
        assert_eq!(pack(&tie)[0], 3);
    }

    #[test]
    fn continuous_payload_and_short_tail() {
        let mut values = [3; 69];
        values[7] = 200;
        values[36] = 128;
        values[53] = 255;
        let bytes = pack(&values);
        assert_eq!(&bytes[..3], &[0x12, 0x22, 2]);
        let bits: usize = 64 + 11 + 64 + 22 + 5 * 2;
        assert_eq!(bytes.len(), 3 + bits.div_ceil(8));
        let mut sparse = [0; 32];
        sparse[0] = 1;
        sparse[1] = 2;
        // Two 13-bit exceptions in index order, no low bits.
        assert_eq!(pack(&sparse), [0x20, 32, 32, 8, 0]);
    }
}
