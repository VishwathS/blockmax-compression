//! Append access directories to the unmodified BIC/PFOR streams.
use super::bic_pfor32_sbd::BicPfor32Sbd;
use super::bic_vpack32_sbd::{Reader, decode_bic, positions, read_varint};
use super::pef_vpack32;
use crate::bs1::{Bs1Format, Encoded, Posting};

pub struct BicPfor32SbdDir;

pub(crate) fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

pub(crate) fn width(bytes: &[u8], c: usize) -> usize {
    usize::from((bytes[c / 2] >> (4 * (c % 2))) & 15)
}

// Only complete chunks ever precede another offset.
pub(crate) fn patched_bits(h: u8) -> usize {
    let b = usize::from(h & 15);
    32 * b + usize::from(h >> 4) * (13 - b)
}

pub(crate) fn unpack(bits: &mut Reader<'_>, h: u8, docs: &[u32], out: &mut Vec<Posting>) {
    let start = out.len();
    let b = usize::from(h & 15);
    for &doc in docs {
        out.push((doc, bits.read(b) as u8));
    }
    for _ in 0..h >> 4 {
        let j = bits.read(5) as usize;
        out[start + j].1 |= (bits.read(8 - b) << b) as u8;
    }
}

// Return the stored last-doc delta, BIC payload and next byte offset.
fn frame(bytes: &[u8], off: usize) -> (u32, &[u8], usize) {
    let mut tail = &bytes[off..];
    let delta = read_varint(&mut tail);
    let len = read_varint(&mut tail) as usize;
    (delta, &tail[..len], bytes.len() - tail.len() + len)
}

pub(super) struct Blocks<'a> {
    pub(super) n: usize,
    bare: &'a [u8],
    pub(super) dir: &'a [u8],
}

impl<'a> Blocks<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        let n = word(bytes, 0) as usize;
        let (bare, dir) = bytes.split_at(bytes.len() - 16 * n.div_ceil(128));
        Self { n, bare, dir }
    }
    fn pos(&self, i: usize) -> usize {
        word(self.dir, 16 * i + 4) as usize
    }
    // Chunk headers and payload. Reads only the last frame's length prefix to find them.
    pub(super) fn values(&self) -> (&'a [u8], &'a [u8]) {
        let (_, _, end) = frame(self.bare, self.pos((self.n - 1) / 128));
        self.bare[end..].split_at(self.n.div_ceil(32))
    }
    pub(super) fn decode(&self, i: usize, docs: &mut [u32]) -> usize {
        let lo = if i == 0 {
            0
        } else {
            word(self.dir, 16 * (i - 1)) + 1
        };
        let (delta, payload, end) = frame(self.bare, self.pos(i));
        let (last, prefix) = docs.split_last_mut().unwrap();
        *last = lo + delta;
        decode_bic(prefix, lo, *last, &mut Reader::new(payload));
        end
    }
}

// Count transitions, so a superblock spanning two frames retains its rank.
pub(super) fn advance(rank: &mut u32, prev: &mut u32, j: u32) {
    *rank += u32::from(*prev != j);
    *prev = j;
}

/// Appends the directory to an already encoded term. `enc` must hold BIC positions, then
/// patched chunk headers and payload, and max-width packed superblock maxima. Only the
/// documents of `list` are used, so the chunks may hold values or residuals.
pub(super) fn append_directory(enc: &mut Encoded, sb: u32, list: &[Posting]) {
    if list.is_empty() {
        return;
    }
    let b = &mut enc.blocks;
    let base = b.len();
    b.reserve(16 * list.len().div_ceil(128));
    let mut pos = 4;
    let mut rank = 0;
    let mut prev = list[0].0 / sb;
    for chunk in list.chunks(128) {
        advance(&mut rank, &mut prev, chunk[0].0 / sb);
        for field in [chunk.last().unwrap().0, pos as u32, 0, rank] {
            b.extend_from_slice(&field.to_le_bytes());
        }
        pos = frame(b, pos).2;
        for &(d, _) in &chunk[1..] {
            advance(&mut rank, &mut prev, d / sb);
        }
    }
    let (bare, dir) = b.split_at_mut(base);
    let mut offset = 0usize;
    for (i, &h) in bare[pos..pos + list.len().div_ceil(32)].iter().enumerate() {
        if i % 4 == 0 {
            dir[4 * i + 8..4 * i + 12].copy_from_slice(&(offset as u32).to_le_bytes());
        }
        offset += patched_bits(h);
    }
    let m = rank + 1;
    let s = &mut enc.superblocks;
    offset = 0;
    for c in 0..(m as usize).div_ceil(32) {
        if c > 0 && c % 8 == 0 {
            s.extend_from_slice(&(offset as u32).to_le_bytes());
        }
        offset += 32 * width(s, c);
    }
    s.extend_from_slice(&m.to_le_bytes());
}

impl Bs1Format for BicPfor32SbdDir {
    fn name(&self) -> &'static str {
        "bic_pfor32_sbd_dir"
    }
    fn describe(&self) -> &'static str {
        "BIC positions and patched values carry per-frame offsets and ranks, with sampled offsets for derived superblock maxima."
    }
    fn encode(&self, docs: u32, sb: u32, list: &[Posting]) -> Encoded {
        let mut enc = BicPfor32Sbd.encode(docs, sb, list);
        append_directory(&mut enc, sb, list);
        enc
    }

    fn decode_blocks(&self, _docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        let b = Blocks::new(&enc.blocks);
        let mut docs = vec![0; b.n];
        let mut pos = 4;
        let mut rank = 0;
        let mut prev = None;
        for (i, chunk) in docs.chunks_mut(128).enumerate() {
            if b.pos(i) != pos {
                return vec![];
            }
            pos = b.decode(i, chunk);
            let first = chunk[0] / sb;
            rank += u32::from(prev.is_some_and(|p| p != first));
            if word(b.dir, 16 * i) != *chunk.last().unwrap() || word(b.dir, 16 * i + 12) != rank {
                return vec![];
            }
            let mut j = first;
            for &d in &chunk[1..] {
                advance(&mut rank, &mut j, d / sb);
            }
            prev = Some(j);
        }
        let (headers, payload) = b.bare[pos..].split_at(b.n.div_ceil(32));
        let mut bits = Reader::new(payload);
        let mut out = Vec::with_capacity(b.n);
        let mut offset = 0;
        for (i, (&h, chunk)) in headers.iter().zip(docs.chunks(32)).enumerate() {
            if i % 4 == 0 && word(b.dir, 4 * i + 8) as usize != offset {
                return vec![];
            }
            unpack(&mut bits, h, chunk, &mut out);
            offset += patched_bits(h);
        }
        out
    }
    fn decode_superblocks(&self, _docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        let b = Blocks::new(&enc.blocks);
        let (mut indices, _) = positions(b.bare);
        for d in &mut indices {
            *d /= sb;
        }
        indices.dedup();
        let s = &enc.superblocks;
        if indices.is_empty() || s.len() < 4 || word(s, s.len() - 4) as usize != indices.len() {
            return vec![];
        }
        let (bare, dir) = s.split_at(s.len() - 4 * indices.len().div_ceil(256));
        let mut offset = 0;
        for c in 0..indices.len().div_ceil(32) {
            if c > 0 && c % 8 == 0 && word(dir, 4 * (c / 8 - 1)) as usize != offset {
                return vec![];
            }
            offset += 32 * width(bare, c);
        }
        pef_vpack32::read_values(&indices, bare)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bs1::superblock_maxima;

    fn locate(b: &Blocks<'_>, target: u32) -> Option<(usize, Vec<u32>)> {
        let entries = b.dir.as_chunks::<16>().0;
        let i = entries.partition_point(|e| word(e, 0) < target);
        if i == entries.len() {
            return None;
        }
        let mut docs = vec![0; 128.min(b.n - i * 128)];
        b.decode(i, &mut docs);
        Some((i, docs))
    }

    fn value_at(_docs: u32, _sb: u32, enc: &Encoded, doc: u32) -> Option<u8> {
        let b = Blocks::new(&enc.blocks);
        let (i, docs) = locate(&b, doc)?;
        let index = docs.iter().position(|&d| d == doc)?;
        let (headers, payload) = b.values();
        let c = index / 32;
        let headers = &headers[4 * i..];
        let offset = word(b.dir, 16 * i + 8) as usize
            + headers[..c]
                .iter()
                .copied()
                .map(patched_bits)
                .sum::<usize>();
        let mut bits = Reader::new(&payload[offset / 8..]);
        bits.read(offset % 8);
        let mut out = Vec::with_capacity(32);
        unpack(
            &mut bits,
            headers[c],
            &docs[c * 32..docs.len().min(c * 32 + 32)],
            &mut out,
        );
        Some(out[index % 32].1)
    }

    fn superblock_max_at(docs: u32, sb: u32, enc: &Encoded, j: u32) -> u8 {
        if j >= docs.div_ceil(sb) {
            return 0;
        }
        let b = Blocks::new(&enc.blocks);
        let Some((i, block)) = locate(&b, j * sb) else {
            return 0;
        };
        let mut rank = word(b.dir, 16 * i + 12);
        let mut prev = block[0] / sb;
        for d in block {
            advance(&mut rank, &mut prev, d / sb);
            if prev >= j {
                break;
            }
        }
        if prev != j {
            return 0;
        }
        let rank = rank as usize;
        let s = &enc.superblocks;
        let m = word(s, s.len() - 4) as usize;
        let (bare, dir) = s.split_at(s.len() - 4 * m.div_ceil(256));
        let payload = &bare[m.div_ceil(64)..];
        let c = rank / 32;
        let w = width(bare, c);
        let group = c / 8;
        // For the eighth chunk, work backwards from the next sample or
        // byte-padded payload end. Otherwise read at most six earlier widths.
        let start = if c % 8 == 7 {
            if (c + 1) * 32 < m {
                word(dir, 4 * group) as usize - 32 * w
            } else {
                (payload.len() - ((m - c * 32) * w).div_ceil(8)) * 8
            }
        } else {
            let sample = if group == 0 {
                0
            } else {
                word(dir, 4 * (group - 1)) as usize
            };
            sample + (group * 8..c).map(|k| 32 * width(bare, k)).sum::<usize>()
        };
        let bit = start + rank % 32 * w;
        let mut bits = Reader::new(&payload[bit / 8..]);
        bits.read(bit % 8);
        bits.read(w) as u8
    }

    fn check(docs: u32, sb: u32, list: &[Posting]) {
        let f = BicPfor32SbdDir;
        let enc = f.encode(docs, sb, list);
        let base = BicPfor32Sbd.encode(docs, sb, list);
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
        let decoded = f.decode_blocks(docs, sb, &enc);
        let upper = f.decode_superblocks(docs, sb, &enc);
        assert_eq!(decoded, list);
        assert_eq!(upper, maxima);
        let lookup = |a: &[Posting], d| a.binary_search_by_key(&d, |p| p.0).ok().map(|i| a[i].1);
        for d in 0..docs {
            assert_eq!(value_at(docs, sb, &enc, d), lookup(&decoded, d), "doc {d}");
        }
        for j in 0..docs.div_ceil(sb) {
            assert_eq!(
                superblock_max_at(docs, sb, &enc, j),
                lookup(&upper, j).unwrap_or(0),
                "sb {j}"
            );
        }
    }

    #[test]
    fn boundaries() {
        for sb in [32, 64, 128] {
            for n in [0, 1, 128, 129, 300] {
                // Shift by five so consecutive frames share a superblock.
                let list: Vec<_> = (0..n)
                    .map(|i| (i + 5, if i % 31 == 0 { 255 } else { 1 }))
                    .collect();
                check(n + 11, sb, &list);
            }
            let sparse: Vec<_> = (0..19001)
                .step_by(37)
                .map(|d| (d, (d % 255 + 1) as u8))
                .collect();
            check(19001, sb, &sparse);
            check(
                227 * sb,
                sb,
                &(0..227).map(|j| (j * sb, 5)).collect::<Vec<_>>(),
            );
        }
    }

    #[test]
    fn directory_bytes_are_pinned() {
        // 129 consecutive documents, all value 1: two frames, five superblocks of 32.
        let list: Vec<_> = (0..129).map(|d| (d, 1)).collect();
        let enc = BicPfor32SbdDir.encode(129, 32, &list);
        let base = BicPfor32Sbd.encode(129, 32, &list);
        let words = |v: &[u32]| v.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<_>>();
        assert_eq!(
            enc.blocks[base.blocks.len()..],
            words(&[127, 4, 0, 0, 128, 6, 128, 4])
        );
        assert_eq!(enc.superblocks[base.superblocks.len()..], words(&[5]));
    }

    #[test]
    fn random_and_corrupt() {
        for sb in [32, 64, 128] {
            let docs = 600 * sb;
            let mut seed = 123u32;
            let mut next = || {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                seed >> 16
            };
            let mut list = Vec::new();
            for d in 0..docs {
                if next() % 13 == 0 {
                    list.push((d, (next() % 255 + 1) as u8));
                }
            }
            assert!(superblock_maxima(&list, sb).len() > 512);
            check(docs, sb, &list);
            let f = BicPfor32SbdDir;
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
            }
        }
    }
}
