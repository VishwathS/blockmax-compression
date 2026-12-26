//! `sb_containers_nibbles` without the values that the superblock level already implies.
//!
//! The value of the only document of a superblock IS the superblock's maximum, so it is not
//! stored again. The stored document count says which superblocks these are.
//!
//! `superblocks`: exactly as in [`sb_containers`](super::sb_containers) (only the offsets
//! into `blocks` have other values).
//!
//! `blocks`: one body per chunk of 256 superblocks:
//! - the containers of all superblocks, as in `sb_containers` (for one document, the byte
//!   that says which one it is);
//! - the low halves (`value & 15`) of all postings in superblocks with 2 or more documents,
//!   in document order, two per byte, low half of the byte first, filled up to a whole byte;
//! - one bit stream, least significant bit first, with the high halves (`value >> 4`) of the
//!   same postings, each in [`high_width`]`(maximum of the superblock)` bits (0 to 4), filled
//!   up to a whole byte.

use super::sb_containers::{
    CHUNK, ENTRY, SbContainers, container_len, entries, parse_chunk, push_postings,
};
use super::sb_containers_nibbles::{high_width, join};
use crate::bs1::{Bs1Format, Encoded, Posting};
use crate::lab::posting::BitWriter;

pub struct SbContainersNibblesImplied;

/// How many values are stored for a superblock whose count byte (documents - 1) is `count`.
#[inline(always)]
pub(crate) fn stored_values(count: u8) -> usize {
    if count == 0 {
        0
    } else {
        usize::from(count) + 1
    }
}

impl Bs1Format for SbContainersNibblesImplied {
    fn name(&self) -> &'static str {
        "sb_containers_nibbles_implied"
    }

    fn describe(&self) -> &'static str {
        "sb_containers_nibbles, except that a superblock with one document stores no value: it is \
         the superblock's stored maximum."
    }

    fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        // Start from `sb_containers`, copy the containers, and split the value bytes.
        let raw = SbContainers.encode(docs, sb, postings);
        let mut superblocks = raw.superblocks.clone();
        let mut blocks = Vec::with_capacity(raw.blocks.len());
        for (i, e) in entries(&raw.superblocks).iter().enumerate() {
            let chunk = parse_chunk(&raw.superblocks, e);
            // The last 4 bytes of an entry are the offset of the chunk's body in `blocks`.
            let end = 2 + ENTRY * (i + 1);
            let offset = u32::try_from(blocks.len()).expect("offset exceeds u32");
            superblocks[end - 4..end].copy_from_slice(&offset.to_le_bytes());

            let size = |c: &u8| container_len(usize::from(*c) + 1, sb);
            let values_at = chunk.blocks_at + chunk.counts.iter().map(size).sum::<usize>();
            blocks.extend_from_slice(&raw.blocks[chunk.blocks_at..values_at]);

            let mut rest = &raw.blocks[values_at..];
            let mut lows = BitWriter::default();
            let mut highs = BitWriter::default();
            for (&max, &c) in chunk.maxima.iter().zip(chunk.counts) {
                let own;
                (own, rest) = rest.split_at(usize::from(c) + 1);
                if c == 0 {
                    continue;
                }
                let width = high_width(max);
                for &v in own {
                    lows.push(u64::from(v & 15), 4);
                    if width > 0 {
                        highs.push(u64::from(v >> 4), width);
                    }
                }
            }
            for bits in [lows, highs] {
                let bytes = bits.words.iter().flat_map(|w| w.to_le_bytes());
                blocks.extend(bytes.take(bits.len.div_ceil(8)));
            }
        }
        Encoded {
            blocks,
            superblocks,
        }
    }

    fn decode_blocks(&self, _: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        let mut out = Vec::new();
        for e in entries(&enc.superblocks) {
            let chunk = parse_chunk(&enc.superblocks, e);
            let size = |c: &u8| container_len(usize::from(*c) + 1, sb);
            let stored: usize = chunk.counts.iter().map(|&c| stored_values(c)).sum();
            let mut container_at = chunk.blocks_at;
            let lows_at = chunk.blocks_at + chunk.counts.iter().map(size).sum::<usize>();
            let (lows, highs) = enc.blocks[lows_at..].split_at(stored.div_ceil(2));
            let (mut first, mut bit) = (0, 0);
            for ((&local, &max), c) in chunk.locals.iter().zip(chunk.maxima).zip(chunk.counts) {
                let (k, width) = (stored_values(*c), high_width(max));
                let values = if k == 0 {
                    vec![max]
                } else {
                    join(lows, first, highs, bit, width, k)
                };
                push_postings(
                    &mut out,
                    (chunk.number * CHUNK + u32::from(local)) * sb,
                    sb,
                    &enc.blocks[container_at..container_at + size(c)],
                    &values,
                );
                container_at += size(c);
                first += k;
                bit += k * width;
            }
        }
        out
    }

    fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        SbContainers.decode_superblocks(docs, sb, enc)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::sb_containers_nibbles::SbContainersNibbles;
    use super::super::sb_containers_nibbles::tests::edge_lists as nibbles_edge_lists;
    use super::*;
    use crate::bs1::superblock_maxima;

    /// The lists of `sb_containers_nibbles` (chunks of 31, 32, 256 and 1 occupied
    /// superblocks, up to all `sb` documents), and lists about one-document superblocks.
    pub(crate) fn edge_lists(sb: u32) -> (u32, Vec<Vec<Posting>>) {
        let (docs, mut lists) = nibbles_edge_lists(sb);
        // Documents per superblock, repeated: only single ones (no value bytes at all), then
        // single ones before, between and after larger ones, with odd and even totals.
        let patterns: [&[u32]; 6] = [
            &[1],
            &[1, 3, 1],
            &[2, 1, 1],
            &[1, 1, 2, 1, sb, 1, 1],
            &[sb, 1],
            &[1, 5, 1, sb / 8 - 1, 1, sb / 8],
        ];
        for pattern in patterns {
            for n in [1, 2, 3, 7, 8, 9, 31, 32, 256, 257] {
                let mut p = Vec::new();
                for j in 0..n {
                    let k = pattern[j as usize % pattern.len()];
                    let max = [1, 15, 16, 255, 40][j as usize % 5];
                    // At the end of the superblock, the largest value last.
                    let first = (j + 1) * sb - k;
                    p.extend((0..k).map(|i| {
                        let v = if i + 1 == k { max } else { 1 + i * 37 % max };
                        (first + i, v as u8)
                    }));
                }
                lists.push(p);
            }
        }
        (docs, lists)
    }

    /// Length of `blocks`, computed from the postings alone.
    fn blocks_len(sb: u32, p: &[Posting]) -> usize {
        p.chunk_by(|a, b| a.0 / sb / 256 == b.0 / sb / 256)
            .map(|chunk| {
                let (mut bytes, mut lows, mut bits) = (0, 0usize, 0usize);
                for g in chunk.chunk_by(|a, b| a.0 / sb == b.0 / sb) {
                    bytes += g.len().min(sb as usize / 8);
                    if g.len() > 1 {
                        let width = match g.iter().map(|x| x.1).max().unwrap() {
                            0..16 => 0,
                            16..32 => 1,
                            32..64 => 2,
                            64..128 => 3,
                            128.. => 4,
                        };
                        lows += g.len();
                        bits += g.len() * width;
                    }
                }
                bytes + lows.div_ceil(2) + bits.div_ceil(8)
            })
            .sum()
    }

    fn check(docs: u32, sb: u32, p: &[Posting]) -> Encoded {
        let format = SbContainersNibblesImplied;
        let enc = format.encode(docs, sb, p);
        assert_eq!(enc.blocks.len(), blocks_len(sb, p));
        // Never larger than the parent, and the same superblock level apart from the last 4
        // bytes of each entry.
        let parent = SbContainersNibbles.encode(docs, sb, p);
        assert!(enc.blocks.len() <= parent.blocks.len());
        let without_offsets = |bytes: &[u8]| {
            let mut bytes = bytes.to_vec();
            for i in 0..entries(&bytes).len() {
                let end = 2 + ENTRY * (i + 1);
                bytes[end - 4..end].fill(0);
            }
            bytes
        };
        assert_eq!(
            without_offsets(&enc.superblocks),
            without_offsets(&parent.superblocks)
        );
        assert_eq!(format.decode_blocks(docs, sb, &enc), p);
        assert_eq!(
            format.decode_superblocks(docs, sb, &enc),
            superblock_maxima(p, sb)
        );
        enc
    }

    #[test]
    fn empty_and_single_postings() {
        for sb in [32, 64, 128] {
            assert_eq!(check(100_000, sb, &[]), Encoded::default());
            for v in [1, 15, 16, 255] {
                // Only the offset byte is left in the document level.
                assert_eq!(check(100_000, sb, &[(3, v)]).blocks, [3]);
                check(100_000, sb, &[(99_999, v)]);
                assert_eq!(check(100_000, sb, &[(0, 3), (99_999, v)]).blocks.len(), 2);
            }
        }
    }

    #[test]
    fn edge_cases() {
        for sb in [32, 64, 128] {
            let (docs, lists) = edge_lists(sb);
            for p in &lists {
                check(docs, sb, p);
            }
        }
    }

    #[test]
    fn hand_written_bytes() {
        let p = [
            (1, 5),
            (32, 17),
            (33, 2),
            (34, 35),
            (64, 9),
            (96, 200),
            (97, 16),
            (98, 1),
            (99, 255),
            (8223, 200),
        ];
        let enc = check(10_000, 32, &p);
        #[rustfmt::skip]
        let superblocks = [
            2, 0, // two chunks
            0, 0, 3, 24, 0, 0, 0, 0, 0, 0, 0, // chunk 0: four superblocks
            1, 0, 0, 36, 0, 0, 0, 16, 0, 0, 0, // chunk 1: one superblock
            0, 1, 2, 3, 5, 35, 9, 255, 0, 2, 0, 3, // numbers, maxima, documents - 1
            0, 200, 0,
        ];
        #[rustfmt::skip]
        let blocks = [
            1, // one document: only its place
            0, 1, 2, // array
            0, // one document
            0x0F, 0, 0, 0, // bitmap
            0x21, 0x83, 0x10, 0x0F, // low halves 1, 2, 3; 8, 0, 1, 15; a zero half
            // High halves 1, 0, 2 in 2 bits each; 12, 1, 0, 15 in 4 bits each (the 12 and
            // the 0 cross a byte boundary); 2 zero bits.
            0b00_10_00_01, 0b0000_0111, 0b0011_1100,
            31, // one document
        ];
        assert_eq!(enc.superblocks, superblocks);
        assert_eq!(enc.blocks, blocks);
    }
}
