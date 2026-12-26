//! Positions of both levels as one tree of bit masks, with the values of
//! [`sb_containers_nibbles_implied`](super::sb_containers_nibbles_implied).
//!
//! A mask says which of its 8 children are occupied, and only occupied children are stored.
//! So no superblock number, no document count and no position list is stored: the numbers of
//! set bits give every count.
//!
//! A *chunk* is 512 consecutive superblocks (8 x 8 x 8); only chunks with a posting are
//! stored. All integers are little-endian, bit 0 of a mask is the first child. An empty term
//! is 0 bytes at both levels.
//!
//! `superblocks`:
//! - u16: number of stored chunks;
//! - one 11-byte entry per chunk: u16 chunk number, u8 top mask (which groups of 64
//!   superblocks are occupied), u32 offset of its body in `superblocks`, u32 offset of its
//!   body in `blocks`;
//! - one body per chunk: one mask per occupied group of 64 (which groups of 8 are occupied),
//!   one mask per occupied group of 8 (which superblocks are occupied), then the n maxima.
//!
//! `blocks`: one body per chunk:
//! - u16: length in bytes of the low halves;
//! - n root masks of `sb / 8` bits (which runs of 8 documents are occupied), filled up to a
//!   whole byte (only needed for sb = 32, where a root is half a byte);
//! - one leaf mask per occupied run (which documents), in document order;
//! - the low halves (`value & 15`) of all postings in superblocks with 2 or more documents,
//!   two per byte, low half of the byte first, filled up to a whole byte;
//! - one bit stream, least significant bit first, with the high halves (`value >> 4`) of the
//!   same postings, each in [`high_width`]`(maximum of the superblock)` bits, filled up to a
//!   whole byte.
//!
//! The value of a superblock's only document is the superblock's maximum and is not stored.

use super::bic_pfor32_sbd_dir::word;
use super::sb_containers_nibbles::{high_width, join};
use crate::bs1::{Bs1Format, Encoded, Posting};
use crate::lab::posting::BitWriter;

pub struct MaskTreeNibbles;

/// Superblocks per chunk.
pub(crate) const CHUNK: u32 = 512;
/// Bytes of one chunk entry.
pub(crate) const ENTRY: usize = 11;

/// Bytes of the root masks of `n` superblocks.
#[inline(always)]
pub(crate) fn roots_len(n: usize, sb: usize) -> usize {
    (n * (sb / 8)).div_ceil(8)
}

/// Root mask number `i`.
#[inline(always)]
pub(crate) fn root(roots: &[u8], i: usize, sb: usize) -> u16 {
    match sb {
        32 => u16::from(roots[i / 2] >> (4 * (i % 2)) & 15),
        64 => u16::from(roots[i]),
        _ => u16::from_le_bytes([roots[2 * i], roots[2 * i + 1]]),
    }
}

/// Puts the stored child masks back at the places that `mask` names: byte `i` of the result
/// is the next child if bit `i` of `mask` is set, else 0.
pub(crate) fn spread(mask: u8, children: &[u8]) -> u64 {
    let places = (0..8).filter(|i| mask >> i & 1 == 1);
    places
        .zip(children)
        .fold(0, |all, (i, &child)| all | u64::from(child) << (8 * i))
}

/// The occupied superblocks of a chunk as 512 bits, and the length of the masks that say so.
/// `body` starts with those masks.
pub(crate) fn chunk_bitmap(top: u8, body: &[u8]) -> ([u64; 8], usize) {
    let mut at = top.count_ones() as usize;
    let middle = spread(top, body).to_le_bytes();
    let words = middle.map(|mask| {
        let bits = spread(mask, &body[at..]);
        at += mask.count_ones() as usize;
        bits
    });
    (words, at)
}

/// The occupied documents of one superblock, from its root and a slice that starts with its
/// leaves.
pub(crate) fn superblock_bitmap(root: u16, leaves: &[u8]) -> [u64; 2] {
    let [lo, hi] = root.to_le_bytes();
    let rest = &leaves[lo.count_ones() as usize..];
    [spread(lo, leaves), spread(hi, rest)]
}

/// The numbers of the set bits, in increasing order.
pub(crate) fn set_bits(words: &[u64]) -> impl Iterator<Item = u32> + '_ {
    (0..64 * words.len() as u32).filter(|&i| words[i as usize / 64] >> (i % 64) & 1 == 1)
}

pub(crate) fn count_bits(words: &[u64]) -> usize {
    words.iter().map(|w| w.count_ones() as usize).sum()
}

/// The chunk entries (none for an empty term).
fn entries(superblocks: &[u8]) -> &[[u8; ENTRY]] {
    if superblocks.is_empty() {
        return &[];
    }
    let count = usize::from(u16::from_le_bytes([superblocks[0], superblocks[1]]));
    superblocks[2..2 + count * ENTRY].as_chunks::<ENTRY>().0
}

/// Number of a chunk, the numbers of its occupied superblocks in the collection, and their
/// maxima.
fn parse_chunk<'a>(superblocks: &'a [u8], e: &[u8; ENTRY]) -> (Vec<u32>, &'a [u8]) {
    let first = u32::from(u16::from_le_bytes([e[0], e[1]])) * CHUNK;
    let body = &superblocks[word(e, 3) as usize..];
    let (words, masks) = chunk_bitmap(e[2], body);
    let numbers: Vec<u32> = set_bits(&words).map(|i| first + i).collect();
    let maxima = &body[masks..masks + numbers.len()];
    (numbers, maxima)
}

/// Bit `i` is set if child `i` is not zero.
fn mask_of(children: &[u8]) -> u8 {
    let set = children.iter().enumerate().filter(|(_, c)| **c != 0);
    set.fold(0, |mask, (i, _)| mask | 1 << i)
}

fn push_nonzero(out: &mut Vec<u8>, masks: &[u8]) {
    out.extend(masks.iter().filter(|m| **m != 0));
}

fn push_stream(out: &mut Vec<u8>, bits: &BitWriter) {
    let bytes = bits.words.iter().flat_map(|w| w.to_le_bytes());
    out.extend(bytes.take(bits.len.div_ceil(8)));
}

/// Appends the body of one chunk to `blocks`; `groups` are its occupied superblocks.
fn push_documents(blocks: &mut Vec<u8>, sb: u32, groups: &[&[Posting]]) {
    let (mut roots, mut leaves) = (BitWriter::default(), Vec::new());
    let (mut lows, mut highs) = (BitWriter::default(), BitWriter::default());
    for g in groups {
        let mut own = [0u8; 16];
        for &(d, _) in *g {
            own[(d % sb / 8) as usize] |= 1 << (d % 8);
        }
        let [lo, hi] = [&own[..8], &own[8..]].map(mask_of);
        roots.push(u64::from(u16::from_le_bytes([lo, hi])), sb as usize / 8);
        push_nonzero(&mut leaves, &own);
        if g.len() > 1 {
            let width = high_width(g.iter().map(|p| p.1).max().unwrap());
            for &(_, v) in *g {
                lows.push(u64::from(v & 15), 4);
                highs.push(u64::from(v >> 4), width);
            }
        }
    }
    // At most 512 * 128 / 2 = 32,768 bytes.
    let lows_len = u16::try_from(lows.len.div_ceil(8)).expect("too many low halves for a u16");
    blocks.extend_from_slice(&lows_len.to_le_bytes());
    push_stream(blocks, &roots);
    blocks.extend(leaves);
    push_stream(blocks, &lows);
    push_stream(blocks, &highs);
}

impl Bs1Format for MaskTreeNibbles {
    fn name(&self) -> &'static str {
        "mask_tree_nibbles"
    }

    fn describe(&self) -> &'static str {
        "Positions of both levels as one tree of 8-way bit masks (no numbers, counts or position \
         lists), raw superblock maxima, and values split into 4 low bits and high bits at the \
         width of the superblock's maximum; a lone document's value is the maximum."
    }

    fn encode(&self, _: u32, sb: u32, postings: &[Posting]) -> Encoded {
        if postings.is_empty() {
            return Encoded::default();
        }
        let chunks: Vec<&[Posting]> = postings
            .chunk_by(|a, b| a.0 / sb / CHUNK == b.0 / sb / CHUNK)
            .collect();
        let count = u16::try_from(chunks.len()).expect("too many chunks for a u16 count");
        let bodies_at = 2 + chunks.len() * ENTRY;
        let offset = |n: usize| u32::try_from(n).expect("offset exceeds u32").to_le_bytes();
        let mut superblocks = count.to_le_bytes().to_vec();
        let (mut bodies, mut blocks) = (Vec::new(), Vec::new());
        for chunk in chunks {
            let number = u16::try_from(chunk[0].0 / sb / CHUNK).expect("chunk number exceeds u16");
            let groups: Vec<&[Posting]> = chunk.chunk_by(|a, b| a.0 / sb == b.0 / sb).collect();
            let mut last = [0u8; 64];
            for g in &groups {
                let local = g[0].0 / sb % CHUNK;
                last[local as usize / 8] |= 1 << (local % 8);
            }
            let mut middle = [0u8; 8];
            for (mask, children) in middle.iter_mut().zip(last.chunks(8)) {
                *mask = mask_of(children);
            }
            superblocks.extend_from_slice(&number.to_le_bytes());
            superblocks.push(mask_of(&middle));
            superblocks.extend_from_slice(&offset(bodies_at + bodies.len()));
            superblocks.extend_from_slice(&offset(blocks.len()));

            push_nonzero(&mut bodies, &middle);
            push_nonzero(&mut bodies, &last);
            bodies.extend(groups.iter().map(|g| g.iter().map(|p| p.1).max().unwrap()));
            push_documents(&mut blocks, sb, &groups);
        }
        superblocks.extend(bodies);
        Encoded {
            blocks,
            superblocks,
        }
    }

    fn decode_blocks(&self, _: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        let mut out = Vec::new();
        for e in entries(&enc.superblocks) {
            let (numbers, maxima) = parse_chunk(&enc.superblocks, e);
            let body = &enc.blocks[word(e, 7) as usize..];
            let lows_len = usize::from(u16::from_le_bytes([body[0], body[1]]));
            let (roots, rest) = body[2..].split_at(roots_len(numbers.len(), sb as usize));
            let root = |i| root(roots, i, sb as usize);
            let leaves = (0..numbers.len()).map(|i| root(i).count_ones() as usize);
            let (mut leaves, rest) = rest.split_at(leaves.sum());
            let (lows, highs) = rest.split_at(lows_len);
            let (mut first, mut bit) = (0, 0);
            for (i, (&number, &max)) in numbers.iter().zip(maxima).enumerate() {
                let bitmap = superblock_bitmap(root(i), leaves);
                leaves = &leaves[root(i).count_ones() as usize..];
                let (k, width) = (count_bits(&bitmap), high_width(max));
                let values = if k == 1 {
                    vec![max]
                } else {
                    let values = join(lows, first, highs, bit, width, k);
                    first += k;
                    bit += k * width;
                    values
                };
                let docs = set_bits(&bitmap).map(|d| number * sb + d);
                out.extend(docs.zip(values));
            }
        }
        out
    }

    fn decode_superblocks(&self, _: u32, _: u32, enc: &Encoded) -> Vec<Posting> {
        let mut out = Vec::new();
        for e in entries(&enc.superblocks) {
            let (numbers, maxima) = parse_chunk(&enc.superblocks, e);
            out.extend(numbers.into_iter().zip(maxima.iter().copied()));
        }
        out
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::sb_containers_nibbles_implied::tests::edge_lists as implied_edge_lists;
    use super::*;
    use crate::bs1::superblock_maxima;

    fn value(d: u32) -> u8 {
        (d.wrapping_mul(2_654_435_761) >> 24) as u8 % 255 + 1
    }

    /// The lists of `sb_containers_nibbles_implied`, and lists around the borders of chunks of
    /// 512 superblocks and of the groups of 64 and 8 inside them.
    pub(crate) fn edge_lists(sb: u32) -> (u32, Vec<Vec<Posting>>) {
        let (docs, mut lists) = implied_edge_lists(sb);
        // Two full chunks: 65,536 stored values per chunk at sb = 128, one more than a u16.
        lists.push((0..1024 * sb).map(|d| (d, value(d))).collect());
        lists.push((0..1024 * sb).map(|d| (d, 1 + (d % 15) as u8)).collect());
        // One and two documents per superblock over a chunk border.
        for n in [511, 512, 513] {
            lists.push((0..n).map(|j| (j * sb + j % sb, value(j))).collect());
            let pairs = (0..n).flat_map(|j| [(j * sb, value(j)), (j * sb + sb - 1, 255)]);
            lists.push(pairs.collect());
        }
        // Single superblocks on both sides of every kind of border.
        for border in [8, 64, 512, 1024] {
            for step in [1, 3, 8, sb - 1] {
                let own = ((border - 1) * sb..(border + 1) * sb).step_by(step as usize);
                lists.push(own.map(|d| (d, value(d))).collect());
            }
        }
        // Whole runs of 8 documents, every other run.
        let runs = (0..600 * sb).filter(|d| d / 8 % 2 == 1);
        lists.push(runs.map(|d| (d, value(d))).collect());
        (docs, lists)
    }

    /// Number of different values of `f`, which must not decrease along the postings.
    fn distinct(p: &[Posting], f: impl Fn(u32) -> u32) -> usize {
        p.chunk_by(|a, b| f(a.0) == f(b.0)).count()
    }

    /// Expected (blocks, superblocks) lengths, computed from the postings alone.
    fn lengths(sb: u32, p: &[Posting]) -> (usize, usize) {
        let (mut blocks, mut superblocks) = (0, if p.is_empty() { 0 } else { 2 });
        for chunk in p.chunk_by(|a, b| a.0 / sb / 512 == b.0 / sb / 512) {
            let n = distinct(chunk, |d| d / sb);
            superblocks +=
                11 + distinct(chunk, |d| d / sb / 64) + distinct(chunk, |d| d / sb / 8) + n;
            let (mut lows, mut bits) = (0usize, 0usize);
            for g in chunk.chunk_by(|a, b| a.0 / sb == b.0 / sb) {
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
            let roots = match sb {
                32 => n.div_ceil(2),
                64 => n,
                _ => 2 * n,
            };
            blocks += 2 + roots + distinct(chunk, |d| d / 8) + lows.div_ceil(2) + bits.div_ceil(8);
        }
        (blocks, superblocks)
    }

    fn check(docs: u32, sb: u32, p: &[Posting]) -> Encoded {
        let enc = MaskTreeNibbles.encode(docs, sb, p);
        assert_eq!((enc.blocks.len(), enc.superblocks.len()), lengths(sb, p));
        assert!(MaskTreeNibbles.decode_blocks(docs, sb, &enc) == p);
        // The superblock level is read without the document level.
        let alone = Encoded {
            blocks: Vec::new(),
            superblocks: enc.superblocks.clone(),
        };
        let maxima = MaskTreeNibbles.decode_superblocks(docs, sb, &alone);
        assert!(maxima == superblock_maxima(p, sb));
        enc
    }

    #[test]
    fn empty_and_single_postings() {
        for sb in [32, 64, 128] {
            assert_eq!(check(100_000, sb, &[]), Encoded::default());
            for v in [1, 15, 16, 255] {
                // The length field, a root and a leaf; no value.
                let len = 2 + sb.div_ceil(64) as usize + 1;
                assert_eq!(check(100_000, sb, &[(3, v)]).blocks.len(), len);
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
            (32, 17),
            (33, 2),
            (34, 35),
            (64, 9),
            (96, 200),
            (97, 16),
            (98, 1),
            (99, 255),
            (512 * 32 + 31, 200),
        ];
        let enc = check(20_000, 32, &p);
        #[rustfmt::skip]
        let superblocks = [
            2, 0, // two chunks
            0, 0, 1, 24, 0, 0, 0, 0, 0, 0, 0, // chunk 0: only the first group of 64
            1, 0, 1, 30, 0, 0, 0, 15, 0, 0, 0, // chunk 1: the same
            1, 0b1111, 5, 35, 9, 255, // the first group of 8, its superblocks, the maxima
            1, 1, 200,
        ];
        #[rustfmt::skip]
        let blocks = [
            4, 0, // bytes of low halves
            0x11, 0x11, // four roots: the first run of each superblock
            0b10, 0b111, 1, 0b1111, // leaves
            0x21, 0x83, 0x10, 0x0F, // low halves 1, 2, 3; 8, 0, 1, 15; a zero half
            // High halves 1, 0, 2 in 2 bits each; 12, 1, 0, 15 in 4 bits each; 2 zero bits.
            0b00_10_00_01, 0b0000_0111, 0b0011_1100,
            0, 0, 0b1000, 0b1000_0000, // one document: no values, its root and leaf
        ];
        assert_eq!(enc.superblocks, superblocks);
        assert_eq!(enc.blocks, blocks);
    }
}
