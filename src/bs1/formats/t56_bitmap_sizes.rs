//! `t56_bitmap` without its group offsets: a group's kind byte already gives its length.
//!
//! One level is: a 16-byte header (slots, occupied groups, payload bytes, 0), the occupancy
//! bitmap, a rank per 8 bitmap words, a payload position per 32 occupied groups (the base, in
//! 2-byte words), one kind byte per occupied group, the group payloads (same bytes as
//! `t56_bitmap`), and 32 zero bytes. A group starts at its base plus the lengths of the groups
//! before it in its chunk of 32. The zero bytes make a 32-byte load of any chunk's kinds safe.

use super::t56_bitmap::{decode_group, encode_group};
use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};
use crate::simdbp::Kernel;

pub struct T56BitmapSizes;

impl Bs1Format for T56BitmapSizes {
    fn name(&self) -> &'static str {
        "t56_bitmap_sizes"
    }
    fn describe(&self) -> &'static str {
        "t56_bitmap without group offsets: they are sums of the group lengths, which the kind bytes give."
    }
    fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        Encoded {
            blocks: encode_row(docs, postings),
            superblocks: encode_row(docs.div_ceil(sb), &superblock_maxima(postings, sb)),
        }
    }
    fn decode_blocks(&self, _: u32, _: u32, enc: &Encoded) -> Vec<Posting> {
        decode_row(&enc.blocks)
    }
    fn decode_superblocks(&self, _: u32, _: u32, enc: &Encoded) -> Vec<Posting> {
        decode_row(&enc.superblocks)
    }
}

const GROUP: u32 = 256;
/// Bitmap words per stored rank.
const SAMPLE: usize = 8;
/// Occupied groups per stored base.
const CHUNK: usize = 32;

/// Payload length, in 2-byte words, of a group with this kind byte: 1..=8 is a packed width
/// (256 values of that many bits), 8 + count means that many 2-byte pairs. At most 128.
#[inline(always)]
pub(crate) fn group_words(kind: u8) -> usize {
    let kind = usize::from(kind);
    if kind > 8 { kind - 8 } else { 16 * kind }
}

fn encode_row(len: u32, postings: &[Posting]) -> Vec<u8> {
    let words = if postings.is_empty() {
        0
    } else {
        len.div_ceil(GROUP * 64) as usize
    };
    let mut bitmap = vec![0u64; words];
    let mut bases = Vec::new();
    let mut kinds = Vec::new();
    let mut payload = Vec::new();
    let kernel = Kernel::best(16);
    for group in postings.chunk_by(|a, b| a.0 / GROUP == b.0 / GROUP) {
        let g = (group[0].0 / GROUP) as usize;
        bitmap[g / 64] |= 1 << (g % 64);
        if kinds.len().is_multiple_of(CHUNK) {
            // Every group has an even number of bytes.
            bases.extend_from_slice(&((payload.len() / 2) as u32).to_le_bytes());
        }
        kinds.push(encode_group(group, kernel, &mut payload));
    }
    let mut row = Vec::with_capacity(
        48 + 8 * words + 4 * words.div_ceil(SAMPLE) + bases.len() + kinds.len() + payload.len(),
    );
    let payload_len = u32::try_from(payload.len()).unwrap();
    for field in [len, kinds.len() as u32, payload_len, 0] {
        row.extend_from_slice(&field.to_le_bytes());
    }
    row.extend(bitmap.iter().flat_map(|w| w.to_le_bytes()));
    let mut rank = 0u32;
    for span in bitmap.chunks(SAMPLE) {
        row.extend_from_slice(&rank.to_le_bytes());
        rank += span.iter().map(|w| w.count_ones()).sum::<u32>();
    }
    for part in [bases, kinds, payload] {
        row.extend_from_slice(&part);
    }
    row.extend_from_slice(&[0; 32]);
    row
}

/// Walks the occupied groups in order with a running payload position. The stored ranks and
/// bases, which only single-group reads need, are checked against the walk, so that a full
/// round trip covers them too.
fn decode_row(row: &[u8]) -> Vec<Posting> {
    let u32s = |bytes: &[u8]| -> Vec<u32> {
        let items = bytes.as_chunks::<4>().0;
        items.iter().map(|&b| u32::from_le_bytes(b)).collect()
    };
    let (header, row) = row.split_at(16);
    let header = u32s(header);
    let count = header[1] as usize;
    if count == 0 {
        return Vec::new();
    }
    let words = header[0].div_ceil(GROUP * 64) as usize;
    let (bitmap, row) = row.split_at(8 * words);
    let (ranks, row) = row.split_at(4 * words.div_ceil(SAMPLE));
    let (bases, row) = row.split_at(4 * count.div_ceil(CHUNK));
    let (kinds, row) = row.split_at(count);
    let payload = &row[..header[2] as usize];
    let (ranks, bases) = (u32s(ranks), u32s(bases));
    let kernel = Kernel::best(16);
    let mut out = Vec::new();
    // Number of the next occupied group, and its first payload word.
    let (mut rank, mut at) = (0, 0);
    for (i, &bytes) in bitmap.as_chunks::<8>().0.iter().enumerate() {
        if i % SAMPLE == 0 {
            assert_eq!(ranks[i / SAMPLE] as usize, rank, "wrong stored rank");
        }
        let mut set = u64::from_le_bytes(bytes);
        while set != 0 {
            let origin = (i as u32 * 64 + set.trailing_zeros()) * GROUP;
            set &= set - 1;
            if rank % CHUNK == 0 {
                assert_eq!(bases[rank / CHUNK] as usize, at, "wrong stored base");
            }
            decode_group(&payload[2 * at..], kinds[rank], origin, kernel, &mut out);
            at += group_words(kinds[rank]);
            rank += 1;
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::t56_bitmap::T56Bitmap;
    use super::*;

    /// How to fill the groups of a test list.
    #[derive(Clone, Copy, Debug)]
    pub(crate) enum Fill {
        /// 256 values of 8 bits: the longest group, 128 words.
        Widest,
        /// One to 56 pairs.
        Pairs,
        /// Packed groups of every width, and pairs.
        Mixed,
    }

    pub(crate) const FILLS: [Fill; 3] = [Fill::Widest, Fill::Pairs, Fill::Mixed];

    /// A list whose occupied groups are `groups`.
    pub(crate) fn list(groups: &[u32], fill: Fill) -> Vec<Posting> {
        let mut out = Vec::new();
        for (k, &g) in groups.iter().enumerate() {
            let k = k as u32;
            let width = match fill {
                Fill::Widest => 8,
                Fill::Pairs => 0,
                Fill::Mixed => k % 9,
            };
            if width == 0 {
                // 8 bits, so that pairs are smaller for every count up to 56.
                out.extend((0..1 + 5 * k % 56).map(|i| (256 * g + 3 * i, 255 - i as u8)));
            } else {
                let top = 1 << (width - 1);
                out.extend((0..256).map(|i| (256 * g + i, (top + (i + k) % top) as u8)));
            }
        }
        out
    }

    /// The same row as `t56_bitmap`'s with its offsets cut out, and the right answers.
    fn check_level(row: &[u8], other: &[u8], len: u32, p: &[Posting]) {
        let count = p.chunk_by(|a, b| a.0 / 256 == b.0 / 256).count();
        let words = if count == 0 {
            0
        } else {
            len.div_ceil(256 * 64) as usize
        };
        let offsets = 16 + 8 * words + 4 * words.div_ceil(8) + 4 * count.div_ceil(32);
        assert_eq!(row.len() + 2 * count, other.len());
        assert_eq!(row[..offsets], other[..offsets]);
        assert_eq!(row[offsets..], other[offsets + 2 * count..]);
        assert_eq!(decode_row(row), p);
    }

    fn check(docs: u32, sb: u32, p: &[Posting]) {
        let row = T56BitmapSizes.encode(docs, sb, p);
        let other = T56Bitmap.encode(docs, sb, p);
        check_level(&row.blocks, &other.blocks, docs, p);
        let maxima = superblock_maxima(p, sb);
        let len = docs.div_ceil(sb);
        check_level(&row.superblocks, &other.superblocks, len, &maxima);
    }

    /// Checks `p`, then the same pattern at the superblock level.
    fn both(len: u32, p: &[Posting]) {
        for sb in [32, 64, 128] {
            check(len, sb, p);
            let spread: Vec<_> = p.iter().map(|&(d, v)| (d * sb, v)).collect();
            check((len - 1) * sb + 1, sb, &spread);
        }
    }

    #[test]
    fn empty_and_partial() {
        check(0, 32, &[]);
        both(519, &[]);
        both(519, &[(518, 255)]);
        both(519, &[(0, 1), (518, 255)]);
    }

    #[test]
    fn numbers_of_groups() {
        for n in [1, 31, 32, 33, 64, 65] {
            for fill in FILLS {
                let groups: Vec<u32> = (0..n).map(|i| 9 * i + 1).collect();
                both(256 * (9 * n + 1), &list(&groups, fill));
            }
        }
    }

    #[test]
    fn longest_chunk() {
        let row = encode_row(33 * 256, &list(&(0..33).collect::<Vec<_>>(), Fill::Widest));
        // One bitmap word and one rank, then the bases: 32 groups of 128 words.
        assert_eq!(row[28..36], [0, 0, 0, 0, 0, 16, 0, 0]);
        assert_eq!(row[36..69], [8; 33]);
    }

    #[test]
    fn lengths_match_the_encoder() {
        for fill in FILLS {
            for g in 0..64 {
                // Group number `g` of a longer list, so every kind of `Mixed` comes up.
                let all = list(&(0..64).collect::<Vec<_>>(), fill);
                let own: Vec<_> = all.into_iter().filter(|p| p.0 / 256 == g).collect();
                let mut payload = Vec::new();
                let kind = encode_group(&own, Kernel::best(16), &mut payload);
                assert_eq!(2 * group_words(kind), payload.len());
            }
        }
    }
}
