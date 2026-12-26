//! `sb_containers` with values stored as bit-packed residuals: superblock maximum - value.
//!
//! `superblocks`: exactly as in [`sb_containers`](super::sb_containers) (only the offsets
//! into `blocks` have other values).
//!
//! `blocks`: one body per chunk of 256 superblocks:
//! - the containers as in `sb_containers`;
//! - one 4-bit width (0 to 8) per superblock with 2 or more documents, in superblock order,
//!   low half of each byte first, filled up to a whole byte. It is the number of bits of
//!   maximum - smallest value, so 0 if all values are equal;
//! - one bit stream, least significant bit first, with the residual of every posting of
//!   those superblocks in document order. There is no padding between superblocks; the
//!   stream is filled up to a whole byte at the end of the chunk.
//!
//! A superblock with one document has neither a width nor a residual: its value is the
//! maximum, which the superblock level already stores.

use super::sb_containers::{
    CHUNK, ENTRY, SbContainers, container_len, entries, parse_chunk, push_postings,
};
use super::sb_containers_packed::{unpack, width};
use crate::bs1::{Bs1Format, Encoded, Posting};
use crate::lab::posting::BitWriter;

pub struct SbContainersRes;

/// Bytes of a chunk's containers, and how many widths follow them.
/// `counts` holds documents - 1 for each occupied superblock.
pub(crate) fn sizes(counts: &[u8], sb: u32) -> (usize, usize) {
    let size = |c: &u8| container_len(usize::from(*c) + 1, sb);
    (
        counts.iter().map(size).sum(),
        counts.iter().filter(|&&c| c > 0).count(),
    )
}

/// The width of every superblock of a chunk (0 for those with one document, which store
/// none) from the packed 4-bit widths.
pub(crate) fn widths(counts: &[u8], packed: &[u8]) -> Vec<usize> {
    let mut stored = packed.iter().flat_map(|b| [b & 15, b >> 4]);
    let of = |&c: &u8| if c > 0 { stored.next().unwrap() } else { 0 };
    counts.iter().map(of).map(usize::from).collect()
}

/// The `k` values of a superblock with maximum `max`, whose residuals of `width` bits start
/// at bit `bit` of `stream`. With width 0 no stored byte is read.
pub(crate) fn values(max: u8, stream: &[u8], bit: usize, width: usize, k: usize) -> Vec<u8> {
    if width == 0 {
        return vec![max; k];
    }
    let mut out = unpack(stream, bit, width, k);
    out.iter_mut().for_each(|r| *r = max - *r);
    out
}

impl Bs1Format for SbContainersRes {
    fn name(&self) -> &'static str {
        "sb_containers_res"
    }

    fn describe(&self) -> &'static str {
        "sb_containers with values stored as superblock maximum - value, packed at a stored \
         4-bit width per superblock; superblocks with one document store no value."
    }

    fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        // Start from `sb_containers`, copy the containers, and repack the value bytes.
        let raw = SbContainers.encode(docs, sb, postings);
        let mut superblocks = raw.superblocks.clone();
        let mut blocks = Vec::with_capacity(raw.blocks.len());
        for (i, e) in entries(&raw.superblocks).iter().enumerate() {
            let chunk = parse_chunk(&raw.superblocks, e);
            // The last 4 bytes of an entry are the offset of the chunk's body in `blocks`.
            let end = 2 + ENTRY * (i + 1);
            let offset = u32::try_from(blocks.len()).expect("offset exceeds u32");
            superblocks[end - 4..end].copy_from_slice(&offset.to_le_bytes());

            let values_at = chunk.blocks_at + sizes(chunk.counts, sb).0;
            blocks.extend_from_slice(&raw.blocks[chunk.blocks_at..values_at]);

            let mut rest = &raw.blocks[values_at..];
            let mut widths = BitWriter::default();
            let mut stream = BitWriter::default();
            for (&max, &c) in chunk.maxima.iter().zip(chunk.counts) {
                let own;
                (own, rest) = rest.split_at(usize::from(c) + 1);
                if c == 0 {
                    continue;
                }
                let w = width(max - own.iter().min().unwrap());
                widths.push(w as u64, 4);
                for &v in own {
                    stream.push(u64::from(max - v), w);
                }
            }
            for bits in [widths, stream] {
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
            let (containers, stored) = sizes(chunk.counts, sb);
            let mut container_at = chunk.blocks_at;
            let widths_at = chunk.blocks_at + containers;
            let stream_at = widths_at + stored.div_ceil(2);
            let widths = widths(chunk.counts, &enc.blocks[widths_at..stream_at]);
            let stream = &enc.blocks[stream_at..];
            let mut bit = 0;
            for (rank, &local) in chunk.locals.iter().enumerate() {
                let k = usize::from(chunk.counts[rank]) + 1;
                let size = container_len(k, sb);
                push_postings(
                    &mut out,
                    (chunk.number * CHUNK + u32::from(local)) * sb,
                    sb,
                    &enc.blocks[container_at..container_at + size],
                    &values(chunk.maxima[rank], stream, bit, widths[rank], k),
                );
                container_at += size;
                bit += k * widths[rank];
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
    use super::super::sb_containers_packed::tests::edge_lists as packed_edge_lists;
    use super::*;
    use crate::bs1::superblock_maxima;

    /// The lists of `sb_containers_packed` (chunks of 31, 32, 256 and 1 occupied
    /// superblocks), and lists for the cases that only residuals have.
    pub(crate) fn edge_lists(sb: u32) -> (u32, Vec<Vec<Posting>>) {
        let (docs, mut lists) = packed_edge_lists(sb);
        for n in [1, 2, 3, 31, 32, 255, 256] {
            // Only one-document superblocks: no width and no stream.
            let one = |j: u32| (j * sb + j % sb, 255 - (j % 255) as u8);
            lists.push((0..n).map(one).collect());
            // All values equal in each superblock: widths, but no stream.
            let own =
                |j: u32| (0..2 + j % (sb - 1)).map(move |i| (j * sb + i, 1 + (j % 255) as u8));
            lists.push((0..n).flat_map(own).collect());
            // Maximum 255 and minimum 1: width 8.
            let own = |j: u32| [(j * sb, 255), (j * sb + sb - 1, 1)];
            lists.push((0..n).flat_map(own).collect());
        }
        // The first and the last superblock of a chunk, and of its neighbours.
        for own in [&[7][..], &[9, 9], &[1, 255, 40]] {
            let list = [0, 255, 256, 511, 512].into_iter().flat_map(|j| {
                let place = move |(i, &v): (usize, &u8)| (j * sb + 3 * i as u32, v);
                own.iter().enumerate().map(place)
            });
            lists.push(list.collect());
        }
        (docs, lists)
    }

    /// Length of `blocks`, computed from the postings alone.
    fn blocks_len(sb: u32, p: &[Posting]) -> usize {
        p.chunk_by(|a, b| a.0 / sb / 256 == b.0 / sb / 256)
            .map(|chunk| {
                let (mut bytes, mut widths, mut bits) = (0, 0usize, 0);
                for g in chunk.chunk_by(|a, b| a.0 / sb == b.0 / sb) {
                    bytes += g.len().min(sb as usize / 8);
                    if g.len() > 1 {
                        let max = g.iter().map(|x| u32::from(x.1)).max().unwrap();
                        let min = g.iter().map(|x| u32::from(x.1)).min().unwrap();
                        widths += 1;
                        // Bits of x = the smallest w with 2^w > x.
                        bits += g.len() * (0..9).find(|w| 1 << w > max - min).unwrap();
                    }
                }
                bytes + widths.div_ceil(2) + bits.div_ceil(8)
            })
            .sum()
    }

    fn check(docs: u32, sb: u32, p: &[Posting]) -> Encoded {
        let enc = SbContainersRes.encode(docs, sb, p);
        assert_eq!(enc.blocks.len(), blocks_len(sb, p));
        let plain = SbContainers.encode(docs, sb, p);
        // The superblock level is that of `sb_containers` apart from the last 4 bytes of
        // each entry.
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
            without_offsets(&plain.superblocks)
        );
        assert_eq!(SbContainersRes.decode_blocks(docs, sb, &enc), p);
        assert_eq!(
            SbContainersRes.decode_superblocks(docs, sb, &enc),
            superblock_maxima(p, sb)
        );
        enc
    }

    #[test]
    fn empty_and_single_postings() {
        for sb in [32, 64, 128] {
            assert_eq!(check(100_000, sb, &[]), Encoded::default());
            for v in [1, 127, 128, 255] {
                // Only the offset byte is left in the document level.
                assert_eq!(check(100_000, sb, &[(0, v)]).blocks, [0]);
                check(100_000, sb, &[(99_999, v)]);
                check(100_000, sb, &[(0, 3), (99_999, v)]);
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
    fn widths_by_hand() {
        // Three superblocks with widths 0, 8 and 1, and one document in the second of four.
        let p = [
            (0, 6),
            (1, 6),
            (40, 77),
            (64, 255),
            (65, 1),
            (96, 2),
            (97, 3),
        ];
        let enc = check(1000, 32, &p);
        #[rustfmt::skip]
        let blocks = [
            0, 1, 8, 0, 1, 0, 1, // arrays
            0x80, 0x01, // widths 0 and 8, then 1 and a filler
            0, 254, 0b01, // residuals
        ];
        assert_eq!(enc.blocks, blocks);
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
        let superblocks = [
            2, 0, // two chunks
            0, 0, 1, 24, 0, 0, 0, 0, 0, 0, 0, // chunk 0: two superblocks
            1, 0, 0, 30, 0, 0, 0, 9, 0, 0, 0, // chunk 1: one superblock
            0, 1, 9, 4, 1, 3, // numbers, maxima, documents - 1
            0, 200, 0,
        ];
        #[rustfmt::skip]
        let blocks = [
            1, 3, // array
            0x0F, 0, 0, 0, // bitmap
            0x23, // widths 3 and 2
            0xC4, 0x06, // 4, 0 in 3 bits each; 3, 2, 1, 0 in 2 bits each; 2 zero bits
            31, // one document: no width and no residual
        ];
        assert_eq!(enc.superblocks, superblocks);
        assert_eq!(enc.blocks, blocks);
    }
}
