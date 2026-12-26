//! `sb_containers` with bit-packed values.
//!
//! `superblocks`: exactly as in [`sb_containers`](super::sb_containers) (only the offsets
//! into `blocks` have other values).
//!
//! `blocks`: one body per chunk of 256 superblocks: the containers as in `sb_containers`,
//! then one bit stream with the values of the chunk's postings in document order. Every
//! value of a superblock takes [`width`]`(maximum of that superblock)` bits, least
//! significant bit first. No width is stored: the maximum already is, and no value of the
//! superblock is larger. There is no padding between superblocks; the stream is filled up
//! to a whole byte at the end of the chunk.

use super::sb_containers::{
    ENTRY, SbContainers, container_len, entries, parse_chunk, push_postings,
};
use crate::bs1::{Bs1Format, Encoded, Posting};
use crate::lab::posting::BitWriter;

pub struct SbContainersPacked;

/// Bits per value in a superblock with maximum `max`.
#[inline(always)]
pub(crate) fn width(max: u8) -> usize {
    8 - max.leading_zeros() as usize
}

/// The `k` values of `width` bits each that start at bit `bit` of `bytes`.
pub(crate) fn unpack(bytes: &[u8], bit: usize, width: usize, k: usize) -> Vec<u8> {
    let value = |i: usize| {
        let at = bit + i * width;
        // A value of at most 8 bits lies in at most two bytes.
        let low = u16::from(bytes[at / 8]);
        let high = u16::from(bytes.get(at / 8 + 1).copied().unwrap_or(0));
        ((low | high << 8) >> (at % 8) & ((1 << width) - 1)) as u8
    };
    (0..k).map(value).collect()
}

impl Bs1Format for SbContainersPacked {
    fn name(&self) -> &'static str {
        "sb_containers_packed"
    }

    fn describe(&self) -> &'static str {
        "sb_containers with each superblock's values packed at the bit width of its stored \
         maximum, as one bit stream per chunk of 256 superblocks."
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

            let docs = |c: &u8| usize::from(*c) + 1;
            let size = |c: &u8| container_len(docs(c), sb);
            let values_at = chunk.blocks_at + chunk.counts.iter().map(size).sum::<usize>();
            blocks.extend_from_slice(&raw.blocks[chunk.blocks_at..values_at]);

            let mut values = raw.blocks[values_at..].iter();
            let mut stream = BitWriter::default();
            for (&max, c) in chunk.maxima.iter().zip(chunk.counts) {
                for &v in values.by_ref().take(docs(c)) {
                    stream.push(u64::from(v), width(max));
                }
            }
            let bytes = stream.words.iter().flat_map(|w| w.to_le_bytes());
            blocks.extend(bytes.take(stream.len.div_ceil(8)));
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
            let docs = |c: &u8| usize::from(*c) + 1;
            let size = |c: &u8| container_len(docs(c), sb);
            let mut container_at = chunk.blocks_at;
            let values_at = chunk.blocks_at + chunk.counts.iter().map(size).sum::<usize>();
            let stream = &enc.blocks[values_at..];
            let mut bit = 0;
            for ((&local, &max), c) in chunk.locals.iter().zip(chunk.maxima).zip(chunk.counts) {
                push_postings(
                    &mut out,
                    (chunk.number * super::sb_containers::CHUNK + u32::from(local)) * sb,
                    sb,
                    &enc.blocks[container_at..container_at + size(c)],
                    &unpack(stream, bit, width(max), docs(c)),
                );
                container_at += size(c);
                bit += docs(c) * width(max);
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
    use super::*;
    use crate::bs1::superblock_maxima;

    /// Chunks of 31, 32, 256 and 1 occupied superblocks; superblocks with 1 posting up to all
    /// `sb`; maxima 1, 127, 128 and 255. The lists differ in the last superblock, whose
    /// values end the level. Returns the number of documents and the lists.
    pub(crate) fn edge_lists(sb: u32) -> (u32, Vec<Vec<Posting>>) {
        let lists = [(1, 1), (1, 255), (sb, 127), (sb, 128), (sb, 255)].map(|last| {
            let mut p = Vec::new();
            for (chunk, n) in [(0, 31), (1, 32), (2, 256), (6, 1)] {
                for i in 0..n {
                    let index = chunk * 256 + if n == 256 { i } else { i * 8 + 7 };
                    let k = [1, sb, sb / 8 - 1, sb / 8, 11][i as usize % 5];
                    let max = [1, 127, 128, 255][i as usize % 4];
                    let (k, max) = if n == 1 { last } else { (k, max) };
                    let first = (index + 1) * sb - k;
                    p.extend((0..k).map(|j| {
                        let v = if j == k / 2 { max } else { 1 + j * 37 % max };
                        (first + j, v as u8)
                    }));
                }
            }
            p
        });
        (7 * 256 * sb, lists.to_vec())
    }

    /// Length of `blocks`, computed from the postings alone.
    fn blocks_len(sb: u32, p: &[Posting]) -> usize {
        p.chunk_by(|a, b| a.0 / sb / 256 == b.0 / sb / 256)
            .map(|chunk| {
                let (mut bytes, mut bits) = (0, 0);
                for g in chunk.chunk_by(|a, b| a.0 / sb == b.0 / sb) {
                    let max = g.iter().map(|x| u32::from(x.1)).max().unwrap();
                    bytes += g.len().min(sb as usize / 8);
                    bits += g.len() * (max.ilog2() as usize + 1);
                }
                bytes + bits.div_ceil(8)
            })
            .sum()
    }

    fn check(docs: u32, sb: u32, p: &[Posting]) -> Encoded {
        let enc = SbContainersPacked.encode(docs, sb, p);
        assert_eq!(enc.blocks.len(), blocks_len(sb, p));
        let plain = SbContainers.encode(docs, sb, p);
        assert_eq!(enc.superblocks.len(), plain.superblocks.len());
        assert_eq!(SbContainersPacked.decode_blocks(docs, sb, &enc), p);
        assert_eq!(
            SbContainersPacked.decode_superblocks(docs, sb, &enc),
            superblock_maxima(p, sb)
        );
        enc
    }

    #[test]
    fn widths() {
        let of = |m| width(m);
        assert_eq!([1, 2, 127, 128, 255].map(of), [1, 2, 7, 8, 8]);
    }

    #[test]
    fn empty_and_single_postings() {
        for sb in [32, 64, 128] {
            assert_eq!(check(100_000, sb, &[]), Encoded::default());
            for v in [1, 127, 128, 255] {
                check(100_000, sb, &[(0, v)]);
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
            0x95, // 5 and 9 in 4 bits each
            0xD1, 0x08, // 1, 2, 3, 4 in 3 bits each, then 4 zero bits
            31, 200,
        ];
        assert_eq!(enc.superblocks, superblocks);
        assert_eq!(enc.blocks, blocks);
    }
}
