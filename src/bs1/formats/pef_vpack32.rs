//! PEF positions followed by chunk widths (low nibble first), then values
//! packed least-significant bit first. Only the final chunk can need padding.

use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};
use crate::lab::pef::PartitionedEf;

pub struct PefVpack32;
const CHUNK: usize = 32;

pub(super) fn write(n: usize, list: &[Posting]) -> Vec<u8> {
    let (positions, values): (Vec<_>, Vec<_>) = list.iter().copied().unzip();
    let mut out = Vec::new();
    PartitionedEf::positions_to_bytes(
        &PartitionedEf::encode_postings(n, &positions, values),
        &mut out,
    );
    write_values(list, &mut out);
    out
}

pub(super) fn write_values(list: &[Posting], out: &mut Vec<u8>) {
    let widths = out.len();
    out.resize(widths + list.chunks(CHUNK).len().div_ceil(2), 0);
    out.reserve(list.len());
    for (i, chunk) in list.chunks(CHUNK).enumerate() {
        let max = chunk.iter().map(|&(_, v)| v).max().unwrap();
        let width = (8 - max.leading_zeros() as u8).max(1);
        out[widths + i / 2] |= width << (4 * (i % 2));

        // At most seven pending bits plus one value fit in a u16.
        let mut pending = 0u16;
        let mut bits = 0;
        for &(_, value) in chunk {
            pending |= u16::from(value) << bits;
            bits += width;
            if bits >= 8 {
                out.push(pending as u8);
                pending >>= 8;
                bits -= 8;
            }
        }
        if bits != 0 {
            out.push(pending as u8);
        }
    }
}

fn read(n: usize, bytes: &[u8]) -> Vec<Posting> {
    let (positions, streams) = PartitionedEf::positions_from_bytes(n, bytes);
    read_values(&positions, streams)
}

pub(crate) fn read_values(positions: &[u32], streams: &[u8]) -> Vec<Posting> {
    let chunks = positions.chunks(CHUNK);
    let (widths, payload) = streams.split_at(chunks.len().div_ceil(2));
    let mut payload = payload.iter().copied();
    let mut out = Vec::with_capacity(positions.len());
    for (i, chunk) in chunks.enumerate() {
        let width = (widths[i / 2] >> (4 * (i % 2))) & 15;
        let mask = (1u16 << width) - 1;
        let mut pending = 0u16;
        let mut bits = 0;
        for &position in chunk {
            if bits < width {
                pending |= u16::from(payload.next().unwrap()) << bits;
                bits += 8;
            }
            out.push((position, (pending & mask) as u8));
            pending >>= width;
            bits -= width;
        }
    }
    debug_assert_eq!(payload.len(), 0);
    out
}

impl Bs1Format for PefVpack32 {
    fn name(&self) -> &'static str {
        "pef_vpack32"
    }
    fn describe(&self) -> &'static str {
        "Both levels use PEF positions and values packed at the maximum bit width per 32 postings."
    }
    fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        Encoded {
            blocks: write(docs as usize, postings),
            superblocks: write(docs.div_ceil(sb) as usize, &superblock_maxima(postings, sb)),
        }
    }
    fn decode_blocks(&self, docs: u32, _sb: u32, enc: &Encoded) -> Vec<Posting> {
        read(docs as usize, &enc.blocks)
    }
    fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        read(docs.div_ceil(sb) as usize, &enc.superblocks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bs1::formats::pef::PefBoth;

    fn check(list: &[Posting]) {
        let docs = 16387;
        let mut previous = None;
        for sb in [32, 64, 128] {
            let maxima = superblock_maxima(list, sb);
            let enc = PefVpack32.encode(docs, sb, list);
            let raw = PefBoth.encode(docs, sb, list);
            assert_eq!(PefVpack32.decode_blocks(docs, sb, &enc), list);
            assert_eq!(PefVpack32.decode_superblocks(docs, sb, &enc), maxima);
            for (packed, reference, items) in [
                (&enc.blocks, &raw.blocks, list),
                (&enc.superblocks, &raw.superblocks, maxima.as_slice()),
            ] {
                let prefix = reference.len() - items.len();
                assert_eq!(&packed[..prefix], &reference[..prefix]);
                let bits: usize = items
                    .chunks(32)
                    .map(|c| {
                        let width = c.iter().map(|p| p.1.ilog2() as usize + 1).max().unwrap();
                        width * c.len()
                    })
                    .sum();
                assert_eq!(
                    packed.len(),
                    prefix + items.len().div_ceil(64) + bits.div_ceil(8)
                );
            }
            if let Some(prev) = previous {
                assert_eq!(enc.blocks, prev);
            }
            previous = Some(enc.blocks);
        }
    }

    #[test]
    fn boundaries_and_width_order() {
        let mut list: Vec<Posting> = (0..65).map(|i| (i, 1)).collect();
        list[63].1 = 255;
        list[64].1 = 5;
        for n in [0, 1, 31, 32, 33, 64, 65] {
            check(&list[..n]);
        }
        let bytes = write(65, &list);
        let (_, tail) = PartitionedEf::positions_from_bytes(65, &bytes);
        assert_eq!(&tail[..6], &[0x81, 0x03, 255, 255, 255, 255]);
        assert_eq!(&tail[37..], &[255, 5]);
    }

    #[test]
    fn random_terms_match_pef_prefixes() {
        let mut seed = 17u32;
        for width in 1..=8 {
            let mut list = Vec::new();
            for doc in 0..16387 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                if seed >> 29 == 0 {
                    list.push((doc, (1 + (seed >> 8) % ((1 << width) - 1)) as u8));
                }
            }
            check(&list);
        }
    }
}
