//! Derive occupied superblocks from the sorted PEF document positions.
//! Only the packed maxima are stored in the superblock stream.

use super::pef_vpack32::{self, PefVpack32};
use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};
use crate::lab::pef::PartitionedEf;

pub struct PefVpack32Sbd;

impl Bs1Format for PefVpack32Sbd {
    fn name(&self) -> &'static str {
        "pef_vpack32_sbd"
    }

    fn describe(&self) -> &'static str {
        "PEF document positions determine occupied superblocks. Both levels pack values in chunks of 32."
    }

    fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        let mut superblocks = Vec::new();
        pef_vpack32::write_values(&superblock_maxima(postings, sb), &mut superblocks);
        Encoded {
            blocks: pef_vpack32::write(docs as usize, postings),
            superblocks,
        }
    }

    fn decode_blocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        PefVpack32.decode_blocks(docs, sb, enc)
    }

    fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        let (mut positions, _) = PartitionedEf::positions_from_bytes(docs as usize, &enc.blocks);
        for doc in &mut positions {
            *doc /= sb;
        }
        positions.dedup();
        pef_vpack32::read_values(&positions, &enc.superblocks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOCS: u32 = 16387;

    fn check(list: &[Posting]) {
        for sb in [32, 64, 128] {
            let enc = PefVpack32Sbd.encode(DOCS, sb, list);
            let baseline = PefVpack32.encode(DOCS, sb, list);
            assert_eq!(enc.blocks, baseline.blocks);
            let (_, values) = PartitionedEf::positions_from_bytes(
                DOCS.div_ceil(sb) as usize,
                &baseline.superblocks,
            );
            assert_eq!(enc.superblocks, values);
            assert_eq!(
                PefVpack32Sbd.decode_superblocks(DOCS, sb, &enc),
                superblock_maxima(list, sb)
            );
            let blocks_only = Encoded {
                blocks: enc.blocks,
                superblocks: Vec::new(),
            };
            assert_eq!(PefVpack32Sbd.decode_blocks(DOCS, sb, &blocks_only), list);
        }
    }

    #[test]
    fn empty_single_clustered_and_partial_last() {
        check(&[]);
        check(&[(199, 255)]);
        check(&[(0, 1), (10, 99), (31, 3)]);
        check(&[(0, 8), (DOCS - 1, 1)]);
    }

    #[test]
    fn occupied_chunk_boundaries() {
        let list: Vec<Posting> = (0..33)
            .map(|i| (128 * i, if i == 32 { 255 } else { 5 }))
            .collect();
        for m in [31, 32, 33] {
            check(&list[..m]);
        }
    }

    #[test]
    fn random_terms() {
        let mut seed = 42u32;
        for shift in 1..=8 {
            let mut list = Vec::new();
            for doc in 0..DOCS {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                if seed >> (32 - shift) == 0 {
                    list.push((doc, (1 + (seed >> 8) % 255) as u8));
                }
            }
            check(&list);
        }
    }

    #[test]
    fn maxima_are_read_from_stored_values() {
        let mut enc = PefVpack32Sbd.encode(DOCS, 64, &[(128, 5)]);
        enc.superblocks[1] = 7;
        assert_eq!(PefVpack32Sbd.decode_superblocks(DOCS, 64, &enc), [(2, 7)]);
    }
}
