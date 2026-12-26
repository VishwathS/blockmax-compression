//! Superblock maxima as in `t56_fdir`, documents in the containers of `sb_containers`.
//!
//! A *chunk* is 256 consecutive superblocks, which is exactly one T56 group of maxima.
//! All integers are little-endian.
//!
//! `superblocks`: byte for byte the superblock level of `t56_fdir`. A superblock is occupied
//! if its maximum is nonzero, so superblock numbers are not stored a second time.
//!
//! `blocks` (0 bytes for an empty term):
//! - locator table: one u32 per chunk, empty chunks included: the offset of the chunk's body
//!   in `blocks`, or 0 for an empty chunk (a real offset is never 0, the table comes first);
//! - one body per non-empty chunk, with n occupied superblocks: n bytes of (documents - 1),
//!   then n containers, then the raw values of all the chunk's postings in document order.
//!   A container for k documents is k offset bytes if k < sb/8, otherwise a bitmap of
//!   sb/8 bytes.

use super::bic_pfor32_sbd_dir::word;
use super::sb_containers::{container_len, push_bitmap, push_postings};
use super::t56_fdir::{T56Fdir, encode_row};
use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};

pub struct T56sbContainers;

/// Superblocks per chunk, and maxima per T56 group.
const CHUNK: u32 = 256;

impl Bs1Format for T56sbContainers {
    fn name(&self) -> &'static str {
        "t56sb_containers"
    }

    fn describe(&self) -> &'static str {
        "Superblock maxima in T56 groups with a fixed directory; documents as a position array or \
         bitmap per occupied superblock plus raw one-byte values, found through one u32 locator \
         per 256 superblocks."
    }

    fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        let superblocks = encode_row(docs.div_ceil(sb), &superblock_maxima(postings, sb));
        if postings.is_empty() {
            return Encoded {
                blocks: Vec::new(),
                superblocks,
            };
        }
        // The locators start as 0 (= empty chunk) and are filled in as bodies are written.
        let mut blocks = vec![0; 4 * docs.div_ceil(sb).div_ceil(CHUNK) as usize];
        for chunk in postings.chunk_by(|a, b| a.0 / sb / CHUNK == b.0 / sb / CHUNK) {
            let locator = 4 * (chunk[0].0 / sb / CHUNK) as usize;
            let body = u32::try_from(blocks.len()).expect("offset exceeds u32");
            blocks[locator..locator + 4].copy_from_slice(&body.to_le_bytes());

            // One group of postings per occupied superblock.
            let groups = || chunk.chunk_by(|a, b| a.0 / sb == b.0 / sb);
            blocks.extend(groups().map(|g| (g.len() - 1) as u8));
            for g in groups() {
                let positions = g.iter().map(|p| p.0 % sb);
                if g.len() < sb as usize / 8 {
                    blocks.extend(positions.map(|p| p as u8));
                } else {
                    push_bitmap(&mut blocks, sb as usize / 8, positions);
                }
            }
            blocks.extend(chunk.iter().map(|p| p.1));
        }
        Encoded {
            blocks,
            superblocks,
        }
    }

    fn decode_blocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        let mut out = Vec::new();
        // The occupied superblocks come from the maxima.
        let occupied = self.decode_superblocks(docs, sb, enc);
        for chunk in occupied.chunk_by(|a, b| a.0 / CHUNK == b.0 / CHUNK) {
            let body = word(&enc.blocks, 4 * (chunk[0].0 / CHUNK) as usize) as usize;
            let mut container_at = body + chunk.len();
            let counts = &enc.blocks[body..container_at];
            let documents = |c: &u8| usize::from(*c) + 1;
            let size = |c: &u8| container_len(documents(c), sb);
            let mut values_at = container_at + counts.iter().map(size).sum::<usize>();
            for (&(index, _), c) in chunk.iter().zip(counts) {
                push_postings(
                    &mut out,
                    index * sb,
                    sb,
                    &enc.blocks[container_at..container_at + size(c)],
                    &enc.blocks[values_at..values_at + documents(c)],
                );
                container_at += size(c);
                values_at += documents(c);
            }
        }
        out
    }

    fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        T56Fdir.decode_superblocks(docs, sb, enc)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn value(d: u32) -> u8 {
        (d % 255) as u8 + 1
    }

    /// Number of documents and postings of a term that has every kind of chunk: 256 occupied
    /// superblocks, none, 256, 1, 31, 32 (pairs), 32 (packed), and a short last chunk whose
    /// last superblock has 5 documents. Superblocks hold 1, sb/8 - 1, sb/8 or sb documents.
    pub(crate) fn all_chunk_kinds(sb: u32) -> (u32, Vec<Posting>) {
        let mut p = Vec::new();
        for (chunk, n) in [(0, 256), (2, 256), (3, 1), (4, 31), (5, 32), (6, 32)] {
            for i in 0..n {
                let index = chunk * 256 + if n == 256 { i } else { 8 * i + 7 };
                let k = [1, sb / 8 - 1, sb / 8, sb][i as usize % 4];
                let end = (index + 1) * sb;
                // Maxima of 1 in chunk 6 make packing smaller than pairs.
                p.extend((end - k..end).map(|d| (d, if chunk == 6 { 1 } else { value(d) })));
            }
        }
        p.push((7 * 256 * sb, 9));
        let last = (7 * 256 + 9) * sb;
        p.extend((last..last + 5).map(|d| (d, value(d))));
        (last + 5, p)
    }

    /// Bytes of `blocks`, computed from the postings alone.
    fn blocks_len(docs: u32, sb: u32, p: &[Posting]) -> usize {
        if p.is_empty() {
            return 0;
        }
        let bodies: usize = p
            .chunk_by(|a, b| a.0 / sb == b.0 / sb)
            .map(|g| 1 + g.len().min(sb as usize / 8) + g.len())
            .sum();
        4 * docs.div_ceil(sb).div_ceil(256) as usize + bodies
    }

    fn check(docs: u32, sb: u32, p: &[Posting]) -> Encoded {
        let enc = T56sbContainers.encode(docs, sb, p);
        assert_eq!(enc.blocks.len(), blocks_len(docs, sb, p));
        assert_eq!(enc.superblocks, T56Fdir.encode(docs, sb, p).superblocks);
        assert_eq!(T56sbContainers.decode_blocks(docs, sb, &enc), p);
        // The maxima need no byte of the document level.
        let only_maxima = Encoded {
            blocks: Vec::new(),
            superblocks: enc.superblocks.clone(),
        };
        assert_eq!(
            T56sbContainers.decode_superblocks(docs, sb, &only_maxima),
            superblock_maxima(p, sb)
        );
        enc
    }

    #[test]
    fn empty_and_single_postings() {
        for sb in [32, 64, 128] {
            check(0, sb, &[]);
            assert!(check(100_000, sb, &[]).blocks.is_empty());
            check(1, sb, &[(0, 7)]);
            check(100_000, sb, &[(0, 1)]);
            check(100_000, sb, &[(99_999, 255)]);
            check(100_000, sb, &[(0, 255), (99_999, 1)]);
        }
    }

    #[test]
    fn every_kind_of_chunk() {
        for sb in [32, 64, 128] {
            let (docs, p) = all_chunk_kinds(sb);
            let enc = check(docs, sb, &p);
            // T56 kinds: 1..=8 packed width, 8 + n for n pairs, 0 empty.
            assert_eq!(enc.superblocks[20..28], [8, 0, 8, 9, 39, 40, 1, 10]);
            // Only the empty chunk has locator 0; the first body follows the table.
            let locators: Vec<_> = (0..8).map(|c| word(&enc.blocks, 4 * c)).collect();
            assert_eq!(locators[..2], [32, 0]);
            assert!(locators[2..].is_sorted_by(|a, b| a < b) && locators[2] > 32);
        }
    }

    #[test]
    fn container_thresholds() {
        for sb in [32, 64, 128] {
            for k in [sb / 8 - 1, sb / 8] {
                let p: Vec<_> = (sb - k..sb).map(|d| (d, value(d))).collect();
                let enc = check(sb, sb, &p);
                assert_eq!(enc.blocks.len(), 4 + 1 + 2 * k as usize);
                // The first container byte: a position, or the (empty) start of a bitmap.
                let first = if k < sb / 8 { (sb - k) as u8 } else { 0 };
                assert_eq!(enc.blocks[5], first);
            }
        }
    }

    #[test]
    fn hand_written_bytes() {
        let p = [
            (1, 5),
            (3, 9),
            (32, 1),
            (33, 2),
            (34, 3),
            (35, 4),
            (8223, 200),
        ];
        let enc = check(10_000, 32, &p);
        #[rustfmt::skip]
        let blocks = [
            8, 0, 0, 0, 22, 0, 0, 0, // locators
            1, 3, // documents - 1
            1, 3, // array
            0x0F, 0, 0, 0, // bitmap
            5, 9, 1, 2, 3, 4, // values
            0, 31, 200, // chunk 1
        ];
        assert_eq!(enc.blocks, blocks);
    }

    #[test]
    fn random_densities() {
        let mut seed = 17u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 16
        };
        for sb in [32, 64, 128] {
            for percent in [1, 33, 90] {
                let docs = 70_001;
                let mut p = Vec::new();
                for d in 0..docs {
                    if next() % 100 < percent {
                        p.push((d, (next() % 255) as u8 + 1));
                    }
                }
                check(docs, sb, &p);
            }
        }
    }
}
