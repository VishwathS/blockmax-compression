//! T56 groups with a fused directory: one 100-byte record per 32 groups.
//!
//! Row layout (both levels, little endian):
//! - header, 16 bytes: u32 row length in slots, u32 payload bytes, 8 zero bytes;
//! - one record per started 32 groups of 256 slots (occupied or not):
//!   u32 start of the record's payload in 2-byte words, 32 kind bytes
//!   (0 = empty, 1..=8 = packed width, 8 + count = pairs), 32 u16 word offsets from
//!   that start;
//! - the group payloads (same bytes as `t56_bitmap`);
//! - 32 zero bytes.
//!
//! This follows the lab's description of a fused directory; it has not been compared
//! byte for byte with Parker's code.
use super::t56_bitmap::{decode_group, encode_group};
use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};
use crate::simdbp::Kernel;

pub struct T56Fdir;

impl Bs1Format for T56Fdir {
    fn name(&self) -> &'static str {
        "t56_fdir"
    }
    fn describe(&self) -> &'static str {
        "A 100-byte record per 32 groups locates groups of 256 stored as up to 56 pairs when smaller, otherwise as SIMDBP values."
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
/// Groups described by one directory record.
const SLOTS: usize = 32;
/// 4 (start) + 32 (kinds) + 32 * 2 (offsets).
const RECORD: usize = 100;
const HEADER: usize = 16;
const TAIL: usize = 32;

fn records(len: u32) -> usize {
    (len.div_ceil(GROUP) as usize).div_ceil(SLOTS)
}

pub(crate) fn encode_row(len: u32, postings: &[Posting]) -> Vec<u8> {
    let kernel = Kernel::best(16);
    let count = records(len);
    let mut directory = Vec::with_capacity(count * RECORD);
    let mut payload = Vec::new();
    let mut groups = postings
        .chunk_by(|a, b| a.0 / GROUP == b.0 / GROUP)
        .peekable();
    for record in 0..count {
        // Every group has an even number of bytes, so this is a whole number of words.
        let start = payload.len() / 2;
        let mut kinds = [0u8; SLOTS];
        let mut offsets = [0u8; 2 * SLOTS];
        for slot in 0..SLOTS {
            // At most 31 earlier groups of 128 words each, so the offset fits in u16.
            // Empty entries (and the padding of the last record) get the current position.
            let offset = (payload.len() / 2 - start) as u16;
            offsets[2 * slot..2 * slot + 2].copy_from_slice(&offset.to_le_bytes());
            let g = record * SLOTS + slot;
            if let Some(group) = groups.next_if(|x| (x[0].0 / GROUP) as usize == g) {
                kinds[slot] = encode_group(group, kernel, &mut payload);
            }
        }
        directory.extend_from_slice(&u32::try_from(start).unwrap().to_le_bytes());
        directory.extend_from_slice(&kinds);
        directory.extend_from_slice(&offsets);
    }
    let mut row = Vec::with_capacity(HEADER + directory.len() + payload.len() + TAIL);
    for field in [len, u32::try_from(payload.len()).unwrap(), 0, 0] {
        row.extend_from_slice(&field.to_le_bytes());
    }
    row.extend_from_slice(&directory);
    row.extend_from_slice(&payload);
    row.extend_from_slice(&[0; TAIL]);
    row
}

fn decode_row(row: &[u8]) -> Vec<Posting> {
    let (header, rest) = row.split_at(HEADER);
    let field = |i: usize| u32::from_le_bytes(header.as_chunks::<4>().0[i]);
    let (directory, rest) = rest.split_at(records(field(0)) * RECORD);
    let payload = &rest[..field(1) as usize];
    let kernel = Kernel::best(16);
    let mut out = Vec::new();
    for (r, record) in directory.as_chunks::<RECORD>().0.iter().enumerate() {
        let start = u32::from_le_bytes(record.as_chunks::<4>().0[0]) as usize;
        let kinds = &record[4..4 + SLOTS];
        let offsets = record[4 + SLOTS..].as_chunks::<2>().0;
        for (slot, (&kind, &offset)) in kinds.iter().zip(offsets).enumerate() {
            if kind != 0 {
                let at = 2 * (start + usize::from(u16::from_le_bytes(offset)));
                let origin = (r * SLOTS + slot) as u32 * GROUP;
                decode_group(&payload[at..], kind, origin, kernel, &mut out);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::t56_bitmap::T56Bitmap;
    use super::*;

    /// The `i`-th u32 of a row header.
    fn field(row: &[u8], i: usize) -> usize {
        u32::from_le_bytes(row.as_chunks::<4>().0[i]) as usize
    }

    fn check_row(row: &[u8], other: &[u8], len: u32, p: &[Posting]) {
        let bytes = field(row, 1);
        let groups = (len as usize).div_ceil(256);
        assert_eq!(row.len(), 48 + 100 * groups.div_ceil(32) + bytes);
        assert_eq!(field(row, 0), len as usize);
        assert_eq!(&row[8..16], &[0; 8]);
        assert_eq!(&row[row.len() - 32..], &[0; 32]);
        // Same payload bytes, in the same order, as `t56_bitmap`.
        assert_eq!(bytes, field(other, 2));
        assert_eq!(
            row[row.len() - 32 - bytes..row.len() - 32],
            other[other.len() - 32 - bytes..other.len() - 32]
        );
        assert_eq!(decode_row(row), p);
    }

    fn check(docs: u32, sb: u32, p: &[Posting]) -> Encoded {
        let enc = T56Fdir.encode(docs, sb, p);
        let other = T56Bitmap.encode(docs, sb, p);
        check_row(&enc.blocks, &other.blocks, docs, p);
        check_row(
            &enc.superblocks,
            &other.superblocks,
            docs.div_ceil(sb),
            &superblock_maxima(p, sb),
        );
        enc
    }

    // Repeat each pattern at the superblock level by spacing documents apart.
    fn both(len: u32, p: &[Posting]) {
        check(len, 64, p);
        let scaled: Vec<_> = p.iter().map(|&(d, v)| (d * 64, v)).collect();
        check((len - 1) * 64 + 1, 64, &scaled);
    }

    #[test]
    fn empty_terms_keep_the_full_directory() {
        assert_eq!(check(0, 32, &[]).blocks.len(), 48);
        assert_eq!(check(33 * 256, 32, &[]).blocks.len(), 48 + 200);
    }

    #[test]
    fn group_counts_and_partial_last_group() {
        for groups in [1, 32, 33] {
            let len = groups * 256;
            both(len, &[]);
            both(len, &[(0, 1), (len - 1, 255)]);
        }
        both(519, &[(0, 1), (518, 255)]);
        both(32 * 256 + 1, &[(32 * 256, 9)]);
    }

    #[test]
    fn thresholds() {
        let mut p = Vec::new();
        for (g, n, v) in [(0, 56, 255), (1, 57, 255), (2, 15, 1), (3, 16, 1)] {
            p.extend((0..n).map(|i| (256 * g + i, v)));
        }
        let enc = check(1024, 64, &p);
        // Kind bytes of the first four groups: pairs, packed 8, pairs, packed 1.
        assert_eq!(&enc.blocks[20..24], &[64, 8, 23, 1]);
        both(1024, &p);
    }

    #[test]
    fn largest_relative_offset() {
        let p: Vec<_> = (0..33 * 256).map(|d| (d, 128 + (d % 127) as u8)).collect();
        let enc = check(33 * 256, 64, &p);
        // Offset of slot 31 in record 0, and the start of record 1.
        assert_eq!(enc.blocks[16 + 98..16 + 100], (31u16 * 128).to_le_bytes());
        assert_eq!(enc.blocks[116..120], (32u32 * 128).to_le_bytes());
        both(33 * 256, &p);
    }

    #[test]
    fn records_control_decoding() {
        let mut enc = check(65537, 64, &[(0, 3), (65536, 7)]);
        // Clearing the first kind byte hides the first group.
        enc.blocks[20] = 0;
        assert_eq!(decode_row(&enc.blocks), [(65536, 7)]);
    }

    #[test]
    fn random_terms() {
        let mut seed = 91u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed
        };
        for sb in [32, 64, 128] {
            for shift in 0..8 {
                let docs = 10000 + next() % 30000;
                let mut p = Vec::new();
                for d in 0..docs {
                    if next() >> 24 < (128 >> shift) {
                        p.push((d, ((next() >> 24) as u8 >> shift).max(1)));
                    }
                }
                check(docs, sb, &p);
            }
        }
    }
}
