//! OptPFD (H3): PForDelta with the per-chunk bit width chosen to minimise size.
//!
//! Format follows Yan, Ding & Suel, "Inverted index compression and query processing
//! with optimized document ordering", WWW 2009 (OptPFD), building on PForDelta
//! (Zukowski, Héman, Nes & Boncz, ICDE 2006) in the NewPFD style: every value's low
//! `b` bits are bit-packed; values `>= 2^b` are exceptions whose positions and high
//! parts are stored separately, compressed with Simple16 (as in Yan et al.).
//!
//! One stream (the chunk's `gap - 1` values, or its `value - 1` values):
//! ```text
//! u32 header   b (bits 0..6) | exceptions (bits 8..16)
//! u32 × ceil(k b / 32)       low b bits of every value, LSB first
//! Simple16     exception index gaps (first index, then index[i] - index[i-1] - 1),
//!              then (high part - 1) for each exception
//! ```
//! `b` is the width minimising the stream's exact byte size (every b from 0 to the
//! largest width is tried).
//!
//! As a chunk codec: `[gaps stream][values stream]`, 128 postings per chunk, skip
//! table in `posting::Chunked`.

use crate::lab::posting::{CHUNK, ChunkCodec, gaps_minus_one, prefix_positions};
use crate::lab::simple::{s16_decode, s16_encode};

fn width(v: u32) -> u32 {
    32 - v.leading_zeros()
}

/// Encodes one stream with low-bit width `b` into `out`.
fn encode_with(xs: &[u32], b: u32, out: &mut Vec<u8>) {
    let mut idx = Vec::new();
    let mut high = Vec::new();
    for (i, &x) in xs.iter().enumerate() {
        if width(x) > b {
            idx.push(i as u32);
            high.push((x >> b) - 1);
        }
    }
    let header = b | ((idx.len() as u32) << 8);
    out.extend_from_slice(&header.to_le_bytes());
    // Low bits, packed LSB-first into u32 words.
    let nwords = (xs.len() * b as usize).div_ceil(32);
    let mut words = vec![0u32; nwords + 1];
    if b > 0 {
        let mask = if b == 32 { u32::MAX } else { (1 << b) - 1 };
        let mut bit = 0usize;
        for &x in xs {
            let v = u64::from(x & mask) << (bit % 32);
            words[bit / 32] |= v as u32;
            words[bit / 32 + 1] |= (v >> 32) as u32;
            bit += b as usize;
        }
    }
    for w in &words[..nwords] {
        out.extend_from_slice(&w.to_le_bytes());
    }
    // Exceptions: index gaps then highs, one Simple16 sequence.
    let mut ex: Vec<u32> = Vec::with_capacity(2 * idx.len());
    let mut prev: i64 = -1;
    for &i in &idx {
        ex.push((i64::from(i) - prev - 1) as u32);
        prev = i64::from(i);
    }
    ex.extend_from_slice(&high);
    s16_encode(&ex, out);
}

/// Appends the smallest OptPFD encoding of `xs` (each < 2^28 so highs fit Simple16).
pub fn pfd_encode(xs: &[u32], out: &mut Vec<u8>) {
    let maxw = xs.iter().map(|&x| width(x)).max().unwrap_or(0);
    let mut best: Option<Vec<u8>> = None;
    let mut tmp = Vec::new();
    for b in 0..=maxw {
        tmp.clear();
        encode_with(xs, b, &mut tmp);
        if best.as_ref().is_none_or(|bst| tmp.len() < bst.len()) {
            best = Some(tmp.clone());
        }
    }
    out.extend_from_slice(&best.expect("at least b = 0"));
}

/// Decodes `n` values into `out[..n]`; returns the bytes read.
#[inline]
pub fn pfd_decode(data: &[u8], n: usize, out: &mut [u32]) -> usize {
    let header = u32::from_le_bytes(data[0..4].try_into().unwrap());
    let b = header & 0x3F;
    let n_ex = (header >> 8) as usize;
    let nwords = (n * b as usize).div_ceil(32);
    let mut at = 4;
    if b == 0 {
        out[..n].fill(0);
    } else {
        let words = &data[at..at + 4 * nwords + 4];
        let rd = |i: usize| u32::from_le_bytes(words[4 * i..4 * i + 4].try_into().unwrap());
        let mask = if b == 32 { u64::MAX } else { (1u64 << b) - 1 };
        let mut bit = 0usize;
        for o in &mut out[..n] {
            let (wi, sh) = (bit / 32, bit % 32);
            // `words` has a spare word (or the following bytes) to read past the end.
            let v = (u64::from(rd(wi)) | (u64::from(rd(wi + 1)) << 32)) >> sh;
            *o = (v & mask) as u32;
            bit += b as usize;
        }
    }
    at += 4 * nwords;
    if n_ex > 0 {
        let mut ex = [0u32; 2 * CHUNK + 32];
        at += s16_decode(&data[at..], 2 * n_ex, &mut ex);
        let mut i: usize = 0;
        for k in 0..n_ex {
            i += ex[k] as usize + usize::from(k > 0);
            out[i] |= (ex[n_ex + k] + 1) << b;
        }
    }
    at
}

#[derive(Clone, Copy, Debug, Default)]
pub struct OptPfdChunk;

impl ChunkCodec for OptPfdChunk {
    fn name(&self) -> String {
        "OptPFD".into()
    }

    fn encode_chunk(&self, positions: &[u32], vals: &[u8], out: &mut Vec<u8>) {
        pfd_encode(&gaps_minus_one(positions), out);
        let v: Vec<u32> = vals.iter().map(|&x| u32::from(x) - 1).collect();
        pfd_encode(&v, out);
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
        let mut buf = [0u32; CHUNK];
        let used = pfd_decode(data, n - 1, &mut buf[1..]);
        positions[1..n].copy_from_slice(&buf[1..n]);
        prefix_positions(first, positions, n);
        pfd_decode(&data[used..], n, &mut buf);
        for (o, &x) in vals[..n].iter_mut().zip(&buf[..n]) {
            *o = (x + 1) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::SplitMix64;

    #[test]
    fn roundtrip_and_exceptions() {
        let mut rng = SplitMix64::new(9);
        let mut cases: Vec<Vec<u32>> = vec![vec![], vec![0], vec![5; 128], vec![(1 << 27) + 3; 7]];
        for _ in 0..200 {
            let n = rng.below(129);
            let small = rng.below(6) as u32;
            cases.push(
                (0..n)
                    .map(|_| {
                        if rng.below(10) == 0 {
                            rng.next_u64() as u32 & ((1 << 20) - 1)
                        } else {
                            rng.next_u64() as u32 & ((1 << small) - 1)
                        }
                    })
                    .collect(),
            );
        }
        for xs in cases {
            let mut b = Vec::new();
            pfd_encode(&xs, &mut b);
            b.extend_from_slice(&[0; 16]); // decoder may read one word past
            let mut out = vec![u32::MAX; xs.len()];
            let used = pfd_decode(&b, xs.len(), &mut out);
            assert_eq!(used, b.len() - 16, "{xs:?}");
            assert_eq!(out, xs);
        }
    }

    #[test]
    fn picks_exceptions_when_cheaper() {
        // 127 zeros and one large value: b = 0 with one exception beats b = 20.
        let mut xs = vec![0u32; 128];
        xs[77] = 1 << 19;
        let mut b = Vec::new();
        pfd_encode(&xs, &mut b);
        assert_eq!(u32::from_le_bytes(b[0..4].try_into().unwrap()) & 0x3F, 0);
        assert!(b.len() <= 12, "{}", b.len());
    }
}
