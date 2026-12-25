//! `bic_pfor32_sbd_res` streams with the directory of `bic_pfor32_sbd_dir` appended.
//!
//! The directory records only where things start and how many occupied superblocks came
//! before, so it works the same whether the value chunks hold values or residuals.

use super::bic_pfor32_sbd_dir::{
    BicPfor32SbdDir, Blocks, advance, append_directory, patched_bits, unpack, width, word,
};
use super::bic_pfor32_sbd_res::{BicPfor32SbdRes, restore_values};
use super::bic_vpack32_sbd::Reader;
use crate::bs1::{Bs1Format, Encoded, Posting};

pub struct BicPfor32SbdResDir;

/// Reads maximum number `rank` (counting only occupied superblocks) from the superblock level.
fn maximum(s: &[u8], rank: usize) -> u8 {
    // The stream ends with one u32 per 8 chunks: the sampled offsets, then the count m.
    let m = word(s, s.len() - 4) as usize;
    let (bare, dir) = s.split_at(s.len() - 4 * m.div_ceil(256));
    let payload = &bare[m.div_ceil(64)..]; // skip the 4-bit chunk widths
    let c = rank / 32;
    let group = c / 8;
    // The first group starts at bit 0, so it has no stored sample.
    let sample = if group == 0 {
        0
    } else {
        word(dir, 4 * (group - 1)) as usize
    };
    let start = sample + (group * 8..c).map(|k| 32 * width(bare, k)).sum::<usize>();
    let w = width(bare, c);
    let bit = start + rank % 32 * w;
    let mut bits = Reader::new(&payload[bit / 8..]);
    bits.read(bit % 8);
    bits.read(w) as u8
}

/// Returns the maximum and the postings of superblock `j`, using the directory instead of
/// decoding the whole term. An empty superblock gives `(0, [])`.
pub fn read_superblock(docs: u32, sb: u32, enc: &Encoded, j: u32) -> (u8, Vec<Posting>) {
    let empty = (0, Vec::new());
    if j >= docs.div_ceil(sb) {
        return empty;
    }
    let b = Blocks::new(&enc.blocks);
    let start = j * sb;
    let end = start.saturating_add(sb);
    // Each 16-byte entry begins with its frame's last document.
    let entries = b.dir.as_chunks::<16>().0;
    let first = entries.partition_point(|e| word(e, 0) < start);
    if first == entries.len() {
        return empty;
    }
    let mut frame_docs = vec![0; 128.min(b.n - first * 128)];
    b.decode(first, &mut frame_docs);

    // Count occupied superblocks from the frame's first posting up to superblock j.
    let mut rank = word(b.dir, 16 * first + 12);
    let mut prev = frame_docs[0] / sb;
    for &d in &frame_docs {
        advance(&mut rank, &mut prev, d / sb);
        if prev >= j {
            break;
        }
    }
    if prev != j {
        return empty;
    }
    let max = maximum(&enc.superblocks, rank as usize);

    let (headers, payload) = b.values();
    let mut out = Vec::new();
    // A superblock has at most 128 postings, so it touches at most two frames.
    for i in first..entries.len().min(first + 2) {
        if i != first {
            // The previous frame already reached the end of the superblock.
            if word(entries[i - 1].as_slice(), 0) >= end - 1 {
                break;
            }
            frame_docs = vec![0; 128.min(b.n - i * 128)];
            b.decode(i, &mut frame_docs);
        }
        // Positions lo..hi inside this frame belong to superblock j.
        let lo = frame_docs.partition_point(|&d| d < start);
        let hi = frame_docs.partition_point(|&d| d < end);
        if lo == hi {
            continue;
        }
        let headers = &headers[4 * i..];
        let mut offset = word(b.dir, 16 * i + 8) as usize;
        for (c, chunk) in frame_docs.chunks(32).enumerate() {
            if c * 32 >= hi {
                break;
            }
            if c * 32 + chunk.len() > lo {
                let mut bits = Reader::new(&payload[offset / 8..]);
                bits.read(offset % 8);
                let mut residuals = Vec::with_capacity(32);
                unpack(&mut bits, headers[c], chunk, &mut residuals);
                out.extend(
                    residuals
                        .into_iter()
                        .filter(|p| p.0 >= start && p.0 < end)
                        .map(|(d, r)| (d, max - r)),
                );
            }
            offset += patched_bits(headers[c]);
        }
    }
    (max, out)
}

impl Bs1Format for BicPfor32SbdResDir {
    fn name(&self) -> &'static str {
        "bic_pfor32_sbd_res_dir"
    }

    fn describe(&self) -> &'static str {
        "BIC positions and patched residuals from superblock maxima, with per-frame offsets and ranks and sampled maxima offsets to read one superblock."
    }

    fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        let mut enc = BicPfor32SbdRes.encode(docs, sb, postings);
        append_directory(&mut enc, sb, postings);
        enc
    }

    fn decode_blocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        // These two calls also check every directory field.
        let residuals = BicPfor32SbdDir.decode_blocks(docs, sb, enc);
        let maxima = self.decode_superblocks(docs, sb, enc);
        if maxima.is_empty() {
            return Vec::new();
        }
        restore_values(sb, residuals, &maxima)
    }

    fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        BicPfor32SbdDir.decode_superblocks(docs, sb, enc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bs1::superblock_maxima;

    fn check(docs: u32, sb: u32, list: &[Posting]) {
        let f = BicPfor32SbdResDir;
        let enc = f.encode(docs, sb, list);
        let base = BicPfor32SbdRes.encode(docs, sb, list);
        let maxima = superblock_maxima(list, sb);
        assert!(enc.blocks.starts_with(&base.blocks));
        assert!(enc.superblocks.starts_with(&base.superblocks));
        assert_eq!(
            enc.blocks.len(),
            base.blocks.len() + 16 * list.len().div_ceil(128)
        );
        assert_eq!(
            enc.superblocks.len(),
            base.superblocks.len() + 4 * maxima.len().div_ceil(256)
        );
        assert_eq!(f.decode_blocks(docs, sb, &enc), list);
        assert_eq!(f.decode_superblocks(docs, sb, &enc), maxima);
        // One past the last superblock must also be empty.
        for j in 0..=docs.div_ceil(sb) {
            let want: Vec<_> = list.iter().copied().filter(|p| p.0 / sb == j).collect();
            let max = want.iter().map(|p| p.1).max().unwrap_or(0);
            assert_eq!(read_superblock(docs, sb, &enc, j), (max, want), "sb {j}");
        }
    }

    fn random(docs: u32, one_in: u32) -> Vec<Posting> {
        let mut seed = 123u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 16
        };
        let mut list = Vec::new();
        for d in 0..docs {
            if next() % one_in == 0 {
                list.push((d, (next() % 255 + 1) as u8));
            }
        }
        list
    }

    #[test]
    fn boundaries() {
        for sb in [32, 64, 128] {
            check(1000, sb, &[]);
            check(1000, sb, &[(777, 255)]);
            // Shifted by five, so a superblock crosses each frame boundary.
            for n in [1, 127, 128, 129, 300, 1000] {
                let list: Vec<_> = (0..n)
                    .map(|i| (i + 5, if i % 31 == 0 { 255 } else { 1 }))
                    .collect();
                check(n + 11, sb, &list);
            }
            // Fully dense, with every value different from its neighbour.
            let dense: Vec<_> = (0..1024).map(|d| (d, (d % 255 + 1) as u8)).collect();
            check(1024, sb, &dense);
            // More than 256 occupied superblocks, so maxima offsets are sampled.
            let many: Vec<_> = (0..600).map(|j| (j * sb, (j % 200 + 1) as u8)).collect();
            check(600 * sb, sb, &many);
        }
    }

    #[test]
    fn random_postings() {
        for sb in [32, 64, 128] {
            for one_in in [2, 13, 300] {
                check(600 * sb, sb, &random(600 * sb, one_in));
            }
        }
    }

    #[test]
    fn corrupt_directory() {
        for sb in [32, 64, 128] {
            let docs = 600 * sb;
            let list = random(docs, 13);
            let f = BicPfor32SbdResDir;
            let enc = f.encode(docs, sb, &list);
            let second = enc.blocks.len() - 16 * list.len().div_ceil(128) + 16;
            for field in [0, 4, 8, 12] {
                let mut bad = enc.clone();
                bad.blocks[second + field] ^= 1;
                assert!(f.decode_blocks(docs, sb, &bad).is_empty());
            }
            for back in [12, 8, 4] {
                let mut bad = enc.clone();
                bad.superblocks[enc.superblocks.len() - back] ^= 1;
                assert!(f.decode_superblocks(docs, sb, &bad).is_empty());
                assert!(f.decode_blocks(docs, sb, &bad).is_empty());
            }
        }
    }
}
