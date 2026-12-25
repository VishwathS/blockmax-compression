//! `bic_pfor32_sbd_res_dir` with the occupied superblock numbers also stored at the
//! superblock level ("sbp" = superblock positions), so reading the superblock maxima never
//! touches the document level.
//!
//! The document level is unchanged. For a non-empty term the superblock level is:
//! 1. a little-endian u32: the byte length of part 2;
//! 2. the baseline's superblock bytes, unchanged (maxima, sampled offsets, count);
//! 3. the occupied superblock numbers, coded with binary interpolative coding.
//!
//! An empty term stores what the baseline stores. There is no directory over part 3, so it
//! is read from its start.

use super::bic_pfor32_sbd_dir::word;
use super::bic_pfor32_sbd_res_dir::BicPfor32SbdResDir;
use super::bic_vpack32_sbd::{positions, write_positions};
use super::pef_vpack32;
use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};

pub struct BicPfor32SbpResDir;

/// Splits a superblock level into the baseline's bytes and the coded superblock numbers.
fn split(superblocks: &[u8]) -> (&[u8], &[u8]) {
    if superblocks.is_empty() {
        return (&[], &[]);
    }
    let len = word(superblocks, 0) as usize;
    superblocks[4..].split_at(len)
}

impl Bs1Format for BicPfor32SbpResDir {
    fn name(&self) -> &'static str {
        "bic_pfor32_sbp_res_dir"
    }

    fn describe(&self) -> &'static str {
        "bic_pfor32_sbd_res_dir plus BIC-coded occupied superblock numbers, so superblock maxima are read without the document level."
    }

    fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        let mut enc = BicPfor32SbdResDir.encode(docs, sb, postings);
        if postings.is_empty() {
            return enc;
        }
        let old = std::mem::take(&mut enc.superblocks);
        let s = &mut enc.superblocks;
        s.extend_from_slice(&(old.len() as u32).to_le_bytes());
        s.extend_from_slice(&old);
        // `write_positions` only looks at the first field: the superblock number.
        s.extend_from_slice(&write_positions(&superblock_maxima(postings, sb)));
        enc
    }

    fn decode_blocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        let base = Encoded {
            blocks: enc.blocks.clone(),
            superblocks: split(&enc.superblocks).0.to_vec(),
        };
        BicPfor32SbdResDir.decode_blocks(docs, sb, &base)
    }

    // Uses `enc.superblocks` only.
    fn decode_superblocks(&self, _docs: u32, _sb: u32, enc: &Encoded) -> Vec<Posting> {
        let (old, coded) = split(&enc.superblocks);
        if old.is_empty() {
            return Vec::new();
        }
        let (indices, _) = positions(coded);
        // The baseline bytes end with the sampled offsets and then the count m. The first
        // sample is not stored, so together they take 4 * ceil(m / 256) bytes.
        let maxima = &old[..old.len() - 4 * indices.len().div_ceil(256)];
        pef_vpack32::read_values(&indices, maxima)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bs1::formats::bic_pfor32_sbd_res_dir::read_superblock;

    fn check(docs: u32, sb: u32, list: &[Posting]) {
        let f = BicPfor32SbpResDir;
        let enc = f.encode(docs, sb, list);
        let base = BicPfor32SbdResDir.encode(docs, sb, list);
        let maxima = superblock_maxima(list, sb);
        assert_eq!(enc.blocks, base.blocks);
        let (old, coded) = split(&enc.superblocks);
        assert_eq!(old, base.superblocks);
        if list.is_empty() {
            assert_eq!(enc.superblocks, base.superblocks);
        } else {
            assert_eq!(coded, write_positions(&maxima));
            assert_eq!(enc.superblocks.len(), 4 + old.len() + coded.len());
        }
        assert_eq!(f.decode_blocks(docs, sb, &enc), list);
        assert_eq!(f.decode_superblocks(docs, sb, &enc), maxima);
        // The superblock level must not need the document level.
        let upper_only = Encoded {
            blocks: Vec::new(),
            superblocks: enc.superblocks.clone(),
        };
        assert_eq!(f.decode_superblocks(docs, sb, &upper_only), maxima);
        // The baseline's single-superblock read works on the recovered bytes.
        let recovered = Encoded {
            blocks: enc.blocks.clone(),
            superblocks: old.to_vec(),
        };
        for j in 0..=docs.div_ceil(sb) {
            let want: Vec<_> = list.iter().copied().filter(|p| p.0 / sb == j).collect();
            let max = want.iter().map(|p| p.1).max().unwrap_or(0);
            assert_eq!(
                read_superblock(docs, sb, &recovered, j),
                (max, want),
                "sb {j}"
            );
        }
    }

    #[test]
    fn empty_and_single() {
        for sb in [32, 64, 128] {
            check(1000, sb, &[]);
            check(1000, sb, &[(0, 1)]);
            check(1000, sb, &[(999, 255)]);
        }
    }

    #[test]
    fn many_occupied_superblocks() {
        for sb in [32, 64, 128] {
            // Around the 128-entry position groups and the 256-maxima samples.
            for m in [127, 128, 129, 256, 257, 600] {
                // Consecutive superblocks (a run), then every third one (gaps).
                for step in [1, 3] {
                    let list: Vec<_> = (0..m)
                        .map(|j| (j * step * sb + j % sb, (j % 255 + 1) as u8))
                        .collect();
                    check(m * step * sb, sb, &list);
                }
            }
        }
    }

    #[test]
    fn dense_and_sparse() {
        for sb in [32, 64, 128] {
            let dense: Vec<_> = (0..4096).map(|d| (d, (d % 255 + 1) as u8)).collect();
            check(4096, sb, &dense);
            let sparse: Vec<_> = (0..100_000)
                .step_by(997)
                .map(|d| (d, (d % 255 + 1) as u8))
                .collect();
            check(100_000, sb, &sparse);
        }
    }
}
