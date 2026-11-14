//! Simple16 and Simple8b word-aligned codes (H3), on `gap - 1` and `value - 1`.
//!
//! - **Simple16**: Zhang, Long & Suel, "Performance of compressed inverted list caching
//!   in search engines", WWW 2008. 32-bit words: 4-bit selector + 28 data bits split by
//!   one of 16 fixed layouts (table below, the one used in Lemire's FastPFor).
//! - **Simple8b**: Anh & Moffat, "Index compression using 64-bit words", Software:
//!   Practice and Experience 40(2), 2010. 64-bit words: 4-bit selector + 60 data bits,
//!   `n` values of `60 / n` bits; selectors 0 and 1 are runs of 240 / 120 zeros
//!   (here: gaps of 1 / values of 1, since we store `x - 1`).
//!
//! The encoder picks, word by word, the first selector whose slots all fit (the usual
//! greedy). A word may be only partly used at the end of a stream: missing values are
//! taken as 0 and the decoder stops at the count it is given.
//!
//! As chunk codecs (via `posting::Chunked`): `[gaps][values]`, each its own stream.

use crate::lab::posting::{CHUNK, ChunkCodec, gaps_minus_one, prefix_positions};

// ---------------------------------------------------------------------------------
// Simple16
// ---------------------------------------------------------------------------------

/// Simple16 layouts: runs of (count, bits), 28 bits per selector.
const S16_LAYOUT: [&[(u8, u8)]; 16] = [
    &[(28, 1)],
    &[(7, 2), (14, 1)],
    &[(7, 1), (7, 2), (7, 1)],
    &[(14, 1), (7, 2)],
    &[(14, 2)],
    &[(1, 4), (8, 3)],
    &[(1, 3), (4, 4), (3, 3)],
    &[(7, 4)],
    &[(4, 5), (2, 4)],
    &[(2, 4), (4, 5)],
    &[(3, 6), (2, 5)],
    &[(2, 5), (3, 6)],
    &[(4, 7)],
    &[(1, 10), (2, 9)],
    &[(2, 14)],
    &[(1, 28)],
];

/// Per selector: slot count and each slot's bit width.
struct S16Table {
    count: [usize; 16],
    width: [[u8; 28]; 16],
}

const fn s16_table() -> S16Table {
    let mut t = S16Table {
        count: [0; 16],
        width: [[0; 28]; 16],
    };
    let mut s = 0;
    while s < 16 {
        let runs = S16_LAYOUT[s];
        let mut k = 0;
        let mut r = 0;
        let mut bits = 0;
        while r < runs.len() {
            let (c, w) = runs[r];
            let mut i = 0;
            while i < c {
                t.width[s][k] = w;
                bits += w as usize;
                k += 1;
                i += 1;
            }
            r += 1;
        }
        assert!(bits == 28);
        t.count[s] = k;
        s += 1;
    }
    t
}

static S16: S16Table = s16_table();

/// Appends the Simple16 code of `xs` (each < 2^28) to `out` as little-endian u32s.
pub fn s16_encode(xs: &[u32], out: &mut Vec<u8>) {
    let mut i = 0;
    while i < xs.len() {
        let sel = (0..16)
            .find(|&s| {
                (0..S16.count[s]).all(|k| {
                    let v = xs.get(i + k).copied().unwrap_or(0);
                    v >> S16.width[s][k] == 0
                })
            })
            .unwrap_or_else(|| panic!("Simple16: value {} >= 2^28", xs[i]));
        let mut word = (sel as u32) << 28;
        let mut shift = 0;
        for k in 0..S16.count[sel] {
            let v = xs.get(i + k).copied().unwrap_or(0);
            word |= v << shift;
            shift += u32::from(S16.width[sel][k]);
        }
        out.extend_from_slice(&word.to_le_bytes());
        i += S16.count[sel];
    }
}

/// Decodes `n` values into `out[..n]` (out may be longer; slots past `n` may be
/// overwritten up to the end of the last word's slots, so `out` needs 28 spare).
/// Returns the bytes read.
#[inline]
pub fn s16_decode(data: &[u8], n: usize, out: &mut [u32]) -> usize {
    let (mut i, mut at) = (0, 0);
    while i < n {
        let word = u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
        at += 4;
        let sel = (word >> 28) as usize;
        let mut w = word;
        let c = S16.count[sel];
        for k in 0..c.min(n - i) {
            let b = S16.width[sel][k];
            out[i + k] = w & ((1 << b) - 1);
            w >>= b;
        }
        i += c;
    }
    at
}

// ---------------------------------------------------------------------------------
// Simple8b
// ---------------------------------------------------------------------------------

/// Simple8b: (count, bits) per selector. Selectors 0/1 are runs of zeros.
const S8B: [(usize, u32); 16] = [
    (240, 0),
    (120, 0),
    (60, 1),
    (30, 2),
    (20, 3),
    (15, 4),
    (12, 5),
    (10, 6),
    (8, 7),
    (7, 8),
    (6, 10),
    (5, 12),
    (4, 15),
    (3, 20),
    (2, 30),
    (1, 60),
];

/// Appends the Simple8b code of `xs` to `out` as little-endian u64s.
pub fn s8b_encode(xs: &[u32], out: &mut Vec<u8>) {
    let mut i = 0;
    while i < xs.len() {
        let rest = xs.len() - i;
        let sel = (0..16)
            .find(|&s| {
                let (c, b) = S8B[s];
                // A run selector needs a full run of real zeros (no padding), so that
                // a 240-slot word is not spent on a short tail.
                if b == 0 && rest < c {
                    return false;
                }
                xs[i..i + c.min(rest)]
                    .iter()
                    .all(|&v| u64::from(v) >> b == 0)
            })
            .expect("Simple8b: every u32 fits selector 15");
        let (c, b) = S8B[sel];
        let mut word = (sel as u64) << 60;
        if b > 0 {
            for (k, &v) in xs[i..i + c.min(rest)].iter().enumerate() {
                word |= u64::from(v) << (k as u32 * b);
            }
        }
        out.extend_from_slice(&word.to_le_bytes());
        i += c;
    }
}

/// Decodes `n` values into `out[..n]`; returns the bytes read.
#[inline]
pub fn s8b_decode(data: &[u8], n: usize, out: &mut [u32]) -> usize {
    let (mut i, mut at) = (0, 0);
    while i < n {
        let word = u64::from_le_bytes(data[at..at + 8].try_into().unwrap());
        at += 8;
        let sel = (word >> 60) as usize;
        let (c, b) = S8B[sel];
        let k_end = c.min(n - i);
        if b == 0 {
            out[i..i + k_end].fill(0);
        } else {
            let mask = (1u64 << b) - 1;
            let mut w = word;
            for o in &mut out[i..i + k_end] {
                *o = (w & mask) as u32;
                w >>= b;
            }
        }
        i += c;
    }
    at
}

// ---------------------------------------------------------------------------------
// Chunk codecs
// ---------------------------------------------------------------------------------

/// Which Simple code a [`SimpleChunk`] uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimpleKind {
    S16,
    S8b,
}

#[derive(Clone, Copy, Debug)]
pub struct SimpleChunk(pub SimpleKind);

impl ChunkCodec for SimpleChunk {
    fn name(&self) -> String {
        match self.0 {
            SimpleKind::S16 => "Simple16".into(),
            SimpleKind::S8b => "Simple8b".into(),
        }
    }

    fn encode_chunk(&self, positions: &[u32], vals: &[u8], out: &mut Vec<u8>) {
        let gaps = gaps_minus_one(positions);
        let v: Vec<u32> = vals.iter().map(|&x| u32::from(x) - 1).collect();
        match self.0 {
            SimpleKind::S16 => {
                s16_encode(&gaps, out);
                s16_encode(&v, out);
            }
            SimpleKind::S8b => {
                s8b_encode(&gaps, out);
                s8b_encode(&v, out);
            }
        }
    }

    #[inline]
    fn decode_chunk(
        &self,
        data: &[u8],
        n: usize,
        first: u32,
        positions: &mut [u32; CHUNK],
        vals: &mut [u8; CHUNK],
    ) {
        // Scratch with room for a last word's spare slots (up to 28 for Simple16).
        let mut buf = [0u32; CHUNK + 32];
        let used = match self.0 {
            SimpleKind::S16 => s16_decode(data, n - 1, &mut buf[1..]),
            SimpleKind::S8b => s8b_decode(data, n - 1, &mut buf[1..]),
        };
        positions[1..n].copy_from_slice(&buf[1..n]);
        prefix_positions(first, positions, n);
        match self.0 {
            SimpleKind::S16 => s16_decode(&data[used..], n, &mut buf),
            SimpleKind::S8b => s8b_decode(&data[used..], n, &mut buf),
        };
        for (o, &x) in vals[..n].iter_mut().zip(&buf[..n]) {
            *o = (x + 1) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::SplitMix64;

    fn streams() -> Vec<Vec<u32>> {
        let mut rng = SplitMix64::new(16);
        let mut v = vec![vec![], vec![0], vec![0; 500], vec![(1 << 28) - 1; 3]];
        for bits in [1u32, 2, 3, 5, 9, 14, 20, 27] {
            v.push(
                (0..333)
                    .map(|_| rng.next_u64() as u32 & ((1 << bits) - 1))
                    .collect(),
            );
        }
        // Mixed: mostly small with rare large values.
        v.push(
            (0..1000)
                .map(|i| if i % 37 == 0 { 1 << 20 } else { (i % 3) as u32 })
                .collect(),
        );
        v
    }

    #[test]
    fn simple16_roundtrip() {
        for xs in streams() {
            let mut b = Vec::new();
            s16_encode(&xs, &mut b);
            let mut out = vec![u32::MAX; xs.len() + 28];
            assert_eq!(s16_decode(&b, xs.len(), &mut out), b.len());
            assert_eq!(&out[..xs.len()], &xs[..]);
        }
    }

    #[test]
    fn simple8b_roundtrip() {
        let mut all = streams();
        all.push(vec![u32::MAX; 4]);
        for xs in all {
            let mut b = Vec::new();
            s8b_encode(&xs, &mut b);
            let mut out = vec![u32::MAX; xs.len() + 240];
            assert_eq!(s8b_decode(&b, xs.len(), &mut out), b.len());
            assert_eq!(&out[..xs.len()], &xs[..]);
        }
        // 500 zeros: two 240-runs (2 words) + 20 zeros in a 60×1 word.
        let mut b = Vec::new();
        s8b_encode(&[0; 500], &mut b);
        assert_eq!(b.len(), 24);
    }

    #[test]
    fn simple16_table_is_28_bits() {
        assert_eq!(
            S16.count,
            [28, 21, 21, 21, 14, 9, 8, 7, 6, 6, 5, 5, 4, 3, 2, 1]
        );
    }
}
