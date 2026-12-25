//! BIC positions and patched residuals from derived superblock maxima.
use super::bic_pfor32_sbd::{self, BicPfor32Sbd};
use super::bic_vpack32_sbd::{positions, write_positions};
use super::pef_vpack32;
use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};

pub struct BicPfor32SbdRes;

/// Turns stored residuals back into values (`max - residual`). `maxima` holds one entry per
/// occupied superblock, in order. A residual that would give a value of zero returns empty.
pub(super) fn restore_values(
    sb: u32,
    mut postings: Vec<Posting>,
    maxima: &[Posting],
) -> Vec<Posting> {
    let mut rank = 0;
    for (doc, r) in &mut postings {
        if *doc / sb != maxima[rank].0 {
            rank += 1;
        }
        let max = maxima[rank].1;
        if *r >= max {
            return Vec::new();
        }
        *r = max - *r;
    }
    postings
}

impl Bs1Format for BicPfor32SbdRes {
    fn name(&self) -> &'static str {
        "bic_pfor32_sbd_res"
    }

    fn describe(&self) -> &'static str {
        "BIC positions in groups of 128 determine occupied superblocks. Patched chunks of 32 store residuals from max-width packed superblock maxima."
    }

    fn encode(&self, _docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        let maxima = superblock_maxima(postings, sb);
        let mut superblocks = Vec::new();
        pef_vpack32::write_values(&maxima, &mut superblocks);
        let mut blocks = write_positions(postings);
        let mut rank = 0;
        let residuals: Vec<_> = postings
            .iter()
            .map(|&(doc, value)| {
                if doc / sb != maxima[rank].0 {
                    rank += 1;
                }
                let r = i16::from(maxima[rank].1) - i16::from(value);
                assert!((0..=254).contains(&r));
                (doc, r as u8)
            })
            .collect();
        bic_pfor32_sbd::write_values(&residuals, &mut blocks);
        Encoded {
            blocks,
            superblocks,
        }
    }

    fn decode_blocks(&self, _docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        let (docs, stream) = positions(&enc.blocks);
        let mut occupied: Vec<_> = docs.iter().map(|doc| doc / sb).collect();
        occupied.dedup();
        let maxima = pef_vpack32::read_values(&occupied, &enc.superblocks);
        restore_values(sb, bic_pfor32_sbd::read_values(&docs, stream), &maxima)
    }

    fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        BicPfor32Sbd.decode_superblocks(docs, sb, enc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(list: &[Posting]) {
        let docs = list.last().map_or(1, |p| p.0 + 1);
        for sb in [32, 64, 128] {
            let enc = BicPfor32SbdRes.encode(docs, sb, list);
            assert_eq!(BicPfor32SbdRes.decode_blocks(docs, sb, &enc), list);
            let maxima = superblock_maxima(list, sb);
            assert_eq!(BicPfor32SbdRes.decode_superblocks(docs, sb, &enc), maxima);
            assert_eq!(
                enc.superblocks,
                BicPfor32Sbd.encode(docs, sb, list).superblocks
            );
            let residuals: Vec<_> = list
                .iter()
                .map(|&(doc, v)| {
                    let i = maxima.binary_search_by_key(&(doc / sb), |p| p.0).unwrap();
                    (doc, maxima[i].1 - v)
                })
                .collect();
            assert_eq!(enc.blocks, BicPfor32Sbd.encode(docs, sb, &residuals).blocks);
        }
    }

    #[test]
    fn boundaries_and_gaps() {
        check(&[]);
        check(&[(37, 255)]);
        for (n, step) in [(129, 1), (300, 1), (400, 37)] {
            check(
                &(0..n)
                    .map(|i| (i * step, (i % 255 + 1) as u8))
                    .collect::<Vec<_>>(),
            );
        }
    }

    #[test]
    fn zero_width_and_single_exception() {
        let mut list: Vec<_> = (0..96).map(|d| (d, 255)).collect();
        check(&list);
        let enc = BicPfor32SbdRes.encode(96, 32, &list);
        assert_eq!(positions(&enc.blocks).1, &[0, 0, 0]);
        list[45].1 = 1;
        check(&list);
        let mut enc = BicPfor32SbdRes.encode(96, 32, &list);
        assert_eq!(&positions(&enc.blocks).1[..3], &[0, 0x10, 0]);
        // One width byte followed by three eight-bit maxima.
        for bad in [254, 253] {
            enc.superblocks[2] = bad;
            assert!(BicPfor32SbdRes.decode_blocks(96, 32, &enc).is_empty());
        }
    }

    #[test]
    fn random_postings() {
        let mut seed = 7u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 8
        };
        let mut doc = 0;
        let list: Vec<_> = (0..4097)
            .map(|_| {
                doc += 1 + next() % 53;
                (doc, (1 + next() % 255) as u8)
            })
            .collect();
        check(&list);
    }
}
