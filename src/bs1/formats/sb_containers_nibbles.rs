//! `sb_containers` with every value split into its low 4 bits and its high bits.
//!
//! `superblocks`: exactly as in [`sb_containers`](super::sb_containers) (only the offsets
//! into `blocks` have other values).
//!
//! `blocks`: one body per chunk of 256 superblocks:
//! - the containers, as in `sb_containers`;
//! - the low halves (`value & 15`) of all postings of the chunk in document order, two per
//!   byte, low half of the byte first, filled up to a whole byte;
//! - one bit stream, least significant bit first, with the high halves (`value >> 4`) of the
//!   same postings. In a superblock with maximum `m` each takes [`high_width`]`(m)` bits (0 to
//!   4). There is no padding between superblocks; the stream is filled up to a whole byte.
//!
//! No width is stored: the maximum already is, and no high half exceeds the maximum's. A
//! superblock with a maximum under 16 has nothing in the bit stream.

use super::sb_containers::{
    CHUNK, ENTRY, SbContainers, container_len, entries, parse_chunk, push_postings,
};
use super::sb_containers_packed::{unpack, width};
use crate::bs1::{Bs1Format, Encoded, Posting};
use crate::lab::posting::BitWriter;

pub struct SbContainersNibbles;

/// Bits per high half in a superblock with maximum `max`.
#[inline(always)]
pub(crate) fn high_width(max: u8) -> usize {
    width(max >> 4)
}

/// The `k` values whose low halves start at half-byte `first` of `lows`, and whose high
/// halves, of `width` bits each, start at bit `bit` of `highs`.
pub(crate) fn join(
    lows: &[u8],
    first: usize,
    highs: &[u8],
    bit: usize,
    width: usize,
    k: usize,
) -> Vec<u8> {
    let mut values = unpack(lows, 4 * first, 4, k);
    // With width 0 there may be no byte at `bit` at all.
    if width > 0 {
        for (v, high) in values.iter_mut().zip(unpack(highs, bit, width, k)) {
            *v |= high << 4;
        }
    }
    values
}

impl Bs1Format for SbContainersNibbles {
    fn name(&self) -> &'static str {
        "sb_containers_nibbles"
    }

    fn describe(&self) -> &'static str {
        "sb_containers with each value split: its low 4 bits at a fixed place, and its high bits \
         packed at the bit width of the high half of the superblock's stored maximum."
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

            let docs = |c: &u8| usize::from(*c) + 1;
            let size = |c: &u8| container_len(docs(c), sb);
            let values_at = chunk.blocks_at + chunk.counts.iter().map(size).sum::<usize>();
            let postings = chunk.counts.iter().map(docs).sum::<usize>();
            blocks.extend_from_slice(&raw.blocks[chunk.blocks_at..values_at]);

            let values = &raw.blocks[values_at..values_at + postings];
            blocks.extend(values.chunks(2).map(|pair| {
                let second = pair.get(1).copied().unwrap_or(0);
                pair[0] & 15 | second << 4
            }));

            let mut values = values.iter();
            let mut stream = BitWriter::default();
            for (&max, c) in chunk.maxima.iter().zip(chunk.counts) {
                let width = high_width(max);
                for &v in values.by_ref().take(docs(c)) {
                    if width > 0 {
                        stream.push(u64::from(v >> 4), width);
                    }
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
            let postings = chunk.counts.iter().map(docs).sum::<usize>();
            let mut container_at = chunk.blocks_at;
            let lows_at = chunk.blocks_at + chunk.counts.iter().map(size).sum::<usize>();
            let (lows, highs) = enc.blocks[lows_at..].split_at(postings.div_ceil(2));
            let (mut first, mut bit) = (0, 0);
            for ((&local, &max), c) in chunk.locals.iter().zip(chunk.maxima).zip(chunk.counts) {
                let (k, width) = (docs(c), high_width(max));
                push_postings(
                    &mut out,
                    (chunk.number * CHUNK + u32::from(local)) * sb,
                    sb,
                    &enc.blocks[container_at..container_at + size(c)],
                    &join(lows, first, highs, bit, width, k),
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
    use super::*;
    use crate::bs1::superblock_maxima;

    const MAXIMA: [u32; 5] = [1, 15, 16, 127, 255];

    /// Chunks of 31, 32, 256 and 1 occupied superblocks; superblocks with 1 posting up to all
    /// `sb`, after odd and even numbers of postings; every maximum of `MAXIMA` with every
    /// count. The lists differ in the last superblock, whose values end the level. Returns
    /// the number of documents and the lists.
    pub(crate) fn edge_lists(sb: u32) -> (u32, Vec<Vec<Posting>>) {
        let mut lists = Vec::new();
        for last_max in MAXIMA {
            for last_k in [1, sb / 8 + 1, sb] {
                let mut p = Vec::new();
                for (chunk, n) in [(0, 31), (1, 32), (2, 256), (6, 1)] {
                    for i in 0..n {
                        let index = chunk * 256 + if n == 256 { i } else { i * 8 + 7 };
                        let k = [1, sb, sb / 8 - 1, sb / 8, 11, 17][i as usize % 6];
                        let max = MAXIMA[i as usize % 5];
                        let (k, max) = if n == 1 { (last_k, last_max) } else { (k, max) };
                        let first = (index + 1) * sb - k;
                        p.extend((0..k).map(|j| {
                            let v = if j == k / 2 { max } else { 1 + j * 37 % max };
                            (first + j, v as u8)
                        }));
                    }
                }
                lists.push(p);
            }
        }
        (7 * 256 * sb, lists)
    }

    /// Length of `blocks`, computed from the postings alone.
    fn blocks_len(sb: u32, p: &[Posting]) -> usize {
        p.chunk_by(|a, b| a.0 / sb / 256 == b.0 / sb / 256)
            .map(|chunk| {
                let (mut bytes, mut bits) = (0, 0);
                for g in chunk.chunk_by(|a, b| a.0 / sb == b.0 / sb) {
                    let width = match g.iter().map(|x| x.1).max().unwrap() {
                        0..16 => 0,
                        16..32 => 1,
                        32..64 => 2,
                        64..128 => 3,
                        128.. => 4,
                    };
                    bytes += g.len().min(sb as usize / 8);
                    bits += g.len() * width;
                }
                bytes + chunk.len().div_ceil(2) + bits.div_ceil(8)
            })
            .sum()
    }

    fn check(docs: u32, sb: u32, p: &[Posting]) -> Encoded {
        let enc = SbContainersNibbles.encode(docs, sb, p);
        assert_eq!(enc.blocks.len(), blocks_len(sb, p));
        let plain = SbContainers.encode(docs, sb, p);
        assert_eq!(enc.superblocks.len(), plain.superblocks.len());
        assert_eq!(SbContainersNibbles.decode_blocks(docs, sb, &enc), p);
        assert_eq!(
            SbContainersNibbles.decode_superblocks(docs, sb, &enc),
            superblock_maxima(p, sb)
        );
        enc
    }

    #[test]
    fn widths() {
        let of = |m| high_width(m);
        assert_eq!(
            [1, 15, 16, 31, 32, 127, 128, 255].map(of),
            [0, 0, 1, 1, 2, 3, 4, 4]
        );
    }

    #[test]
    fn empty_and_single_postings() {
        for sb in [32, 64, 128] {
            assert_eq!(check(100_000, sb, &[]), Encoded::default());
            for v in [1, 15, 16, 127, 255] {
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
        let p = [(1, 5), (32, 17), (33, 2), (34, 35), (35, 4), (8223, 200)];
        let enc = check(10_000, 32, &p);
        #[rustfmt::skip]
        let superblocks = [
            2, 0, // two chunks
            0, 0, 1, 24, 0, 0, 0, 0, 0, 0, 0, // chunk 0: two superblocks
            1, 0, 0, 30, 0, 0, 0, 9, 0, 0, 0, // chunk 1: one superblock
            0, 1, 5, 35, 0, 3, // numbers, maxima, documents - 1
            0, 200, 0,
        ];
        #[rustfmt::skip]
        let blocks = [
            1, // array
            0x0F, 0, 0, 0, // bitmap
            0x15, 0x32, 0x04, // low halves 5, 1, 2, 3, 4, then a zero half
            0b00_10_00_01, // high halves 1, 0, 2, 0 in 2 bits each; none for the first
            31, 0x08, 0x0C, // 200 = 12 * 16 + 8
        ];
        assert_eq!(enc.superblocks, superblocks);
        assert_eq!(enc.blocks, blocks);
    }
}
