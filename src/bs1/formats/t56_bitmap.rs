//! T56 groups with a sampled occupancy bitmap and word offsets.
use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};
use crate::simdbp::Kernel;

pub struct T56Bitmap;

impl Bs1Format for T56Bitmap {
    fn name(&self) -> &'static str {
        "t56_bitmap"
    }
    fn describe(&self) -> &'static str {
        "A ranked bitmap locates occupied groups of 256 stored as up to 56 pairs when smaller, otherwise as SIMDBP values."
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
const SAMPLE: usize = 8;
const CHUNK: usize = 32;

fn encode_row(len: u32, postings: &[Posting]) -> Vec<u8> {
    let mut bitmap = vec![
        0u64;
        if postings.is_empty() {
            0
        } else {
            len.div_ceil(GROUP * 64) as usize
        }
    ];
    let mut bases = Vec::new();
    let mut offsets = Vec::new();
    let mut kinds = Vec::new();
    let mut payload = Vec::new();
    let kernel = Kernel::best(16);
    let mut base = 0;
    for group in postings.chunk_by(|a, b| a.0 / GROUP == b.0 / GROUP) {
        let g = (group[0].0 / GROUP) as usize;
        bitmap[g / 64] |= 1 << (g % 64);
        // Both representations have even byte lengths. Each group takes at most 128 words.
        let start = payload.len() / 2;
        if kinds.len().is_multiple_of(CHUNK) {
            base = start;
            bases.extend_from_slice(&(base as u32).to_le_bytes());
        }
        offsets.extend_from_slice(&((start - base) as u16).to_le_bytes());
        kinds.push(encode_group(group, kernel, &mut payload));
    }
    let mut row = Vec::with_capacity(
        48 + bitmap.len() * 8
            + bitmap.len().div_ceil(SAMPLE) * 4
            + bases.len()
            + 3 * kinds.len()
            + payload.len(),
    );
    for field in [
        len,
        kinds.len() as u32,
        u32::try_from(payload.len()).unwrap(),
        0,
    ] {
        row.extend_from_slice(&field.to_le_bytes());
    }
    row.extend(bitmap.iter().flat_map(|w| w.to_le_bytes()));
    let mut rank = 0u32;
    for span in bitmap.chunks(SAMPLE) {
        row.extend_from_slice(&rank.to_le_bytes());
        rank += span.iter().map(|w| w.count_ones()).sum::<u32>();
    }
    for part in [bases, offsets, kinds, payload] {
        row.extend_from_slice(&part);
    }
    row.extend_from_slice(&[0; 32]);
    row
}

fn decode_row(row: &[u8]) -> Vec<Posting> {
    let (header, row) = row.split_at(16);
    let field = |i: usize| u32::from_le_bytes(header.as_chunks::<4>().0[i]) as usize;
    let count = field(1);
    if count == 0 {
        return Vec::new();
    }
    let words = field(0).div_ceil(256 * 64);
    let (bitmap, row) = row.split_at(words * 8);
    let (samples, row) = row.split_at(words.div_ceil(SAMPLE) * 4);
    let (bases, row) = row.split_at(count.div_ceil(CHUNK) * 4);
    let (offsets, row) = row.split_at(count * 2);
    let (kinds, row) = row.split_at(count);
    let payload = &row[..field(2)];
    let bitmap = bitmap.as_chunks::<8>().0;
    let kernel = Kernel::best(16);
    let mut out = Vec::new();
    for (i, &bytes) in bitmap.iter().enumerate() {
        let word = u64::from_le_bytes(bytes);
        let mut remaining = word;
        while remaining != 0 {
            let bit = remaining.trailing_zeros();
            remaining &= remaining - 1;
            let origin = (i as u32 * 64 + bit) * GROUP;
            // Enumerate set bits, but resolve each address independently by rank.
            let span = i / SAMPLE;
            let prefix = u32::from_le_bytes(samples.as_chunks::<4>().0[span]);
            let before = bitmap[span * SAMPLE..i]
                .iter()
                .map(|&b| u64::from_le_bytes(b).count_ones())
                .sum::<u32>();
            let rank = (prefix + before + (word & ((1u64 << bit) - 1)).count_ones()) as usize;
            let base = u32::from_le_bytes(bases.as_chunks::<4>().0[rank / CHUNK]);
            let offset = u16::from_le_bytes(offsets.as_chunks::<2>().0[rank]);
            let data = &payload[2 * (base as usize + offset as usize)..];
            decode_group(data, kinds[rank], origin, kernel, &mut out);
        }
    }
    out
}

/// Appends one occupied group of 256 slots to `payload` and returns its kind byte:
/// 1..=8 is the packed width, 8 + count means (position, value) pairs.
/// Shared with `t56_fdir`. `group` is nonempty and lies in a single group.
pub(super) fn encode_group(group: &[Posting], kernel: Kernel, payload: &mut Vec<u8>) -> u8 {
    let width = (8 - group.iter().map(|p| p.1).max().unwrap().leading_zeros()) as usize;
    if group.len() <= 56 && 2 * group.len() < 32 * width {
        for &(p, v) in group {
            payload.extend_from_slice(&[p as u8, v]);
        }
        8 + group.len() as u8
    } else {
        let mut values = [0u16; 256];
        for &(p, v) in group {
            values[p as u8 as usize] = v.into();
        }
        let mut packed = [0u16; 128];
        let words = &mut packed[..16 * width];
        kernel.pack(16, width, &values, words);
        payload.extend(words.iter().flat_map(|w| w.to_le_bytes()));
        width as u8
    }
}

/// Decodes one occupied group. `data` starts at the group's first byte (it may run on),
/// `origin` is the slot number of the group's first position.
pub(super) fn decode_group(
    data: &[u8],
    kind: u8,
    origin: u32,
    kernel: Kernel,
    out: &mut Vec<Posting>,
) {
    let kind = usize::from(kind);
    if kind > 8 {
        for &[pos, value] in &data.as_chunks::<2>().0[..kind - 8] {
            out.push((origin + u32::from(pos), value));
        }
    } else {
        let mut packed = [0u16; 128];
        let words = &mut packed[..16 * kind];
        for (dst, &bytes) in words.iter_mut().zip(data.as_chunks::<2>().0) {
            *dst = u16::from_le_bytes(bytes);
        }
        let mut values = [0u16; 256];
        kernel.unpack(16, kind, words, &mut values);
        for (pos, value) in values.into_iter().enumerate() {
            if value != 0 {
                out.push((origin + pos as u32, value as u8));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_bytes(row: &[u8], len: u32, p: &[Posting]) {
        let mut kinds = Vec::new();
        let mut bytes = 0;
        for group in p.chunk_by(|a, b| a.0 >> 8 == b.0 >> 8) {
            let bits = group
                .iter()
                .map(|&(_, v)| u8::BITS - v.leading_zeros())
                .max()
                .unwrap() as usize;
            let n = group.len();
            if n <= 56 && n < 16 * bits {
                bytes += 2 * n;
                kinds.push((n + 8) as u8);
            } else {
                bytes += 32 * bits;
                kinds.push(bits as u8);
            }
        }
        let occ = kinds.len();
        let groups = (len as usize).div_ceil(256);
        let words = if occ == 0 { 0 } else { groups.div_ceil(64) };
        let start = 16 + 8 * words + 4 * words.div_ceil(8) + 4 * occ.div_ceil(32) + 2 * occ;
        assert_eq!(row.len(), start + occ + bytes + 32);
        assert_eq!(&row[start..start + occ], kinds);
        assert_eq!(&row[row.len() - 32..], &[0; 32]);
        for (i, x) in [len, occ as u32, bytes as u32, 0].into_iter().enumerate() {
            assert_eq!(row.as_chunks::<4>().0[i], x.to_le_bytes());
        }
        assert_eq!(decode_row(row), p);
    }

    fn check(docs: u32, sb: u32, p: &[Posting]) -> Encoded {
        let enc = T56Bitmap.encode(docs, sb, p);
        check_bytes(&enc.blocks, docs, p);
        check_bytes(
            &enc.superblocks,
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
    fn empty_and_partial() {
        check(0, 32, &[]);
        both(519, &[]);
        both(519, &[(0, 1), (518, 255)]);
    }

    #[test]
    fn thresholds() {
        let mut p = Vec::new();
        for (g, n, v) in [(0, 56, 255), (1, 57, 255), (2, 15, 1), (3, 16, 1)] {
            p.extend((0..n).map(|i| (256 * g + i, v)));
        }
        both(1024, &p);
    }

    #[test]
    fn rank_and_base_boundaries() {
        let p: Vec<_> = (0..32)
            .chain([511, 512, 513])
            .enumerate()
            .map(|(i, g)| (256 * g + i as u32, i as u8 + 1))
            .collect();
        both(514 * 256, &p);
    }

    #[test]
    fn maximum_relative_offset() {
        let p: Vec<_> = (0..65 * 256).map(|d| (d, 128 + (d % 127) as u8)).collect();
        both(65 * 256, &p);
    }

    #[test]
    fn bitmap_controls_decoding() {
        let mut enc = check(65537, 64, &[(0, 3), (65536, 7)]);
        for row in [&mut enc.blocks, &mut enc.superblocks] {
            row[16] ^= 1;
            assert_ne!(decode_row(row).len(), 2);
        }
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
