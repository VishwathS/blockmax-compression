//! Impact clipping at 128: the same layout and code as `clip64_bic_pfor32_sbd`, with the
//! cutoff moved from 64 to 128.
//!
//! `blocks` is: u32 byte length of the first list; the first list (every posting, value
//! `min(v, 128) - 1`); the second list (only postings with `v > 128`, value `v - 129`).

use super::clip64_bic_pfor32_sbd as clip;
use crate::bs1::{Bs1Format, Encoded, Posting};

pub struct Clip128BicPfor32Sbd;

/// Largest value the first list can hold.
const CUT: u8 = 128;

impl Bs1Format for Clip128BicPfor32Sbd {
    fn name(&self) -> &'static str {
        "clip128_bic_pfor32_sbd"
    }

    fn describe(&self) -> &'static str {
        "Each list is cut at 128: all documents with capped values, then the documents above 128 with the excess, both as BIC positions and patched 32-value chunks. Superblocks as in bic_pfor32_sbd."
    }

    fn encode(&self, _docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        clip::encode::<CUT>(sb, postings)
    }

    fn decode_blocks(&self, _docs: u32, _sb: u32, enc: &Encoded) -> Vec<Posting> {
        clip::decode_blocks::<CUT>(enc)
    }

    fn decode_superblocks(&self, _docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        clip::decode_superblocks(sb, enc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bs1::formats::bic_pfor32_sbd::BicPfor32Sbd;
    use crate::bs1::formats::bic_vpack32_sbd::positions;
    use crate::bs1::superblock_maxima;

    const DOCS: u32 = 16387;

    fn check(list: &[Posting]) {
        for sb in [32, 64, 128] {
            let enc = Clip128BicPfor32Sbd.encode(DOCS, sb, list);
            assert_eq!(
                enc.blocks,
                Clip128BicPfor32Sbd.encode(DOCS, 32, list).blocks
            );
            assert_eq!(
                enc.superblocks,
                BicPfor32Sbd.encode(DOCS, sb, list).superblocks
            );
            assert_eq!(Clip128BicPfor32Sbd.decode_blocks(DOCS, sb, &enc), list);
            assert_eq!(
                Clip128BicPfor32Sbd.decode_superblocks(DOCS, sb, &enc),
                superblock_maxima(list, sb)
            );
        }
    }

    /// Number of postings in the second list.
    fn above_count(list: &[Posting]) -> usize {
        let blocks = Clip128BicPfor32Sbd.encode(DOCS, 64, list).blocks;
        let first_len = u32::from_le_bytes(blocks[..4].try_into().unwrap()) as usize;
        positions(&blocks[4 + first_len..]).0.len()
    }

    #[test]
    fn empty_and_values_around_the_cut() {
        check(&[]);
        for v in [1, 127, 128, 129, 255] {
            check(&[(DOCS - 1, v)]);
            assert_eq!(above_count(&[(DOCS - 1, v)]), usize::from(v > 128));
        }
    }

    #[test]
    fn second_list_empty_or_full() {
        let low: Vec<_> = (0..500).map(|d| (d * 3, (d % 128 + 1) as u8)).collect();
        check(&low);
        assert_eq!(above_count(&low), 0);
        let high: Vec<_> = (0..500).map(|d| (d * 3, (d % 127 + 129) as u8)).collect();
        check(&high);
        assert_eq!(above_count(&high), 500);
    }

    #[test]
    fn random_postings() {
        let mut seed = 17u32;
        let mut list = Vec::new();
        for d in 0..DOCS {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            if seed >> 28 < 3 {
                list.push((d, ((seed >> 8) % 255 + 1) as u8));
            }
        }
        check(&list);
    }

    #[test]
    fn corrupted_second_list_value_changes_the_decode() {
        let list = [(5, 255)];
        let mut enc = Clip128BicPfor32Sbd.encode(DOCS, 64, &list);
        // The last byte is the only second-list value: 255 - 129 = 126.
        assert_eq!(enc.blocks.last(), Some(&126));
        *enc.blocks.last_mut().unwrap() -= 1;
        assert_eq!(
            Clip128BicPfor32Sbd.decode_blocks(DOCS, 64, &enc),
            [(5, 254)]
        );
        // An amount that would give a value above 255 is rejected.
        *enc.blocks.last_mut().unwrap() = 127;
        assert_eq!(Clip128BicPfor32Sbd.decode_blocks(DOCS, 64, &enc), []);
    }
}
