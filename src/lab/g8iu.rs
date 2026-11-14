//! VarintG8IU (H3) with SSSE3 shuffle decode.
//!
//! Format: Stepanov, Gangolli, Rose, Ernst & Oberoi, "SIMD-based decoding of posting
//! lists", CIKM 2011 ("group of 8 bytes, incomplete, unary descriptor"). Each group is
//! one descriptor byte followed by 8 data bytes. Integers take 1–4 bytes (little
//! endian) and never straddle groups; if the next integer does not fit in what is left
//! of the 8 bytes, those bytes are padding. Descriptor bit `i` is 1 when data byte `i`
//! is the LAST byte of an integer (so `popcount` = integers in the group; trailing
//! padding bytes have 0 bits). Decoding one group: two `pshufb`s with masks looked up
//! by the descriptor write up to 8 u32s.
//!
//! Stream per chunk: postings interleaved as `v0-1, g1-1, v1-1, g2-1, v2-1, ...`
//! (`g` = d-gap; the first position is in the skip table), `2n - 1` integers. The point
//! is to test whether SIMD byte-aligned decode of (gap, value) pairs beats the hybrid's
//! u16 pairs on nonzero windows.

use std::sync::OnceLock;

use crate::lab::posting::{CHUNK, ChunkCodec};

/// Per descriptor: integer count and two 16-byte shuffle masks (outputs 0..4, 4..8).
struct Table {
    count: [u8; 256],
    masks: [[[u8; 16]; 2]; 256],
}

fn table() -> &'static Table {
    static T: OnceLock<Box<Table>> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Box::new(Table {
            count: [0; 256],
            masks: [[[0x80; 16]; 2]; 256],
        });
        for d in 0..256usize {
            let mut start = 0usize; // first byte of the current integer
            let mut k = 0usize; // integers so far
            for i in 0..8 {
                if (d >> i) & 1 == 1 {
                    let len = i + 1 - start;
                    if len <= 4 {
                        // Output u32 k, bytes 0..len come from data bytes start.. (the
                        // data register starts with the descriptor byte, hence + 1).
                        for j in 0..len {
                            t.masks[d][k / 4][4 * (k % 4) + j] = (1 + start + j) as u8;
                        }
                    }
                    k += 1;
                    start = i + 1;
                }
            }
            t.count[d] = k as u8;
        }
        t
    })
}

fn nbytes(x: u32) -> usize {
    match x {
        0..=0xFF => 1,
        0x100..=0xFFFF => 2,
        0x1_0000..=0xFF_FFFF => 3,
        _ => 4,
    }
}

/// Appends the G8IU code of `xs` to `out`.
pub fn g8iu_encode(xs: &[u32], out: &mut Vec<u8>) {
    let mut i = 0;
    while i < xs.len() {
        let mut desc = 0u8;
        let mut data = [0u8; 8];
        let mut used = 0;
        while i < xs.len() {
            let len = nbytes(xs[i]);
            if used + len > 8 {
                break;
            }
            data[used..used + len].copy_from_slice(&xs[i].to_le_bytes()[..len]);
            used += len;
            desc |= 1 << (used - 1);
            i += 1;
        }
        out.push(desc);
        out.extend_from_slice(&data);
    }
}

/// Scalar reference decoder: `n` integers into `out[..n]`; returns bytes read.
pub fn g8iu_decode_scalar(data: &[u8], n: usize, out: &mut [u32]) -> usize {
    let (mut i, mut at) = (0, 0);
    while i < n {
        let desc = data[at];
        let mut start = 0;
        for b in 0..8 {
            if (desc >> b) & 1 == 1 {
                let mut v = [0u8; 4];
                v[..b + 1 - start].copy_from_slice(&data[at + 1 + start..at + 2 + b]);
                if i < n {
                    out[i] = u32::from_le_bytes(v);
                }
                i += 1;
                start = b + 1;
            }
        }
        at += 9;
    }
    at
}

/// SSSE3 decoder. `out` needs 8 spare slots past `n`; `data` needs 16 readable bytes
/// from every group start (the row keeps zero padding after its payload).
///
/// # Safety
/// The CPU must support SSSE3.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "ssse3")]
pub unsafe fn g8iu_decode_ssse3(data: &[u8], n: usize, out: &mut [u32]) -> usize {
    use std::arch::x86_64::*;
    let t = table();
    let (mut i, mut at) = (0usize, 0usize);
    while i < n {
        assert!(at + 16 <= data.len() && i + 8 <= out.len());
        let desc = usize::from(data[at]);
        unsafe {
            let reg = _mm_loadu_si128(data.as_ptr().add(at) as *const __m128i);
            let m0 = _mm_loadu_si128(t.masks[desc][0].as_ptr() as *const __m128i);
            let m1 = _mm_loadu_si128(t.masks[desc][1].as_ptr() as *const __m128i);
            let p = out.as_mut_ptr().add(i) as *mut __m128i;
            _mm_storeu_si128(p, _mm_shuffle_epi8(reg, m0));
            _mm_storeu_si128(p.add(1), _mm_shuffle_epi8(reg, m1));
        }
        i += usize::from(t.count[desc]);
        at += 9;
    }
    at
}

#[derive(Clone, Copy, Debug)]
pub struct G8iuChunk {
    simd: bool,
}

impl Default for G8iuChunk {
    fn default() -> Self {
        #[cfg(target_arch = "x86_64")]
        let simd = std::arch::is_x86_feature_detected!("ssse3");
        #[cfg(not(target_arch = "x86_64"))]
        let simd = false;
        let _ = table(); // build the table outside any timed code
        G8iuChunk { simd }
    }
}

impl ChunkCodec for G8iuChunk {
    fn name(&self) -> String {
        "VarintG8IU".into()
    }

    fn encode_chunk(&self, positions: &[u32], vals: &[u8], out: &mut Vec<u8>) {
        let mut xs = Vec::with_capacity(2 * positions.len());
        xs.push(u32::from(vals[0]) - 1);
        for i in 1..positions.len() {
            xs.push(positions[i] - positions[i - 1] - 1);
            xs.push(u32::from(vals[i]) - 1);
        }
        g8iu_encode(&xs, out);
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
        let mut buf = [0u32; 2 * CHUNK + 8];
        let cnt = 2 * n - 1;
        if self.simd {
            #[cfg(target_arch = "x86_64")]
            // SAFETY: SSSE3 detected in `default()`.
            unsafe {
                g8iu_decode_ssse3(data, cnt, &mut buf);
            }
        } else {
            g8iu_decode_scalar(data, cnt, &mut buf);
        }
        let mut p = first;
        positions[0] = p;
        vals[0] = (buf[0] + 1) as u8;
        for i in 1..n {
            p += buf[2 * i - 1] + 1;
            positions[i] = p;
            vals[i] = (buf[2 * i] + 1) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::SplitMix64;

    #[test]
    fn scalar_and_simd_roundtrip() {
        let mut rng = SplitMix64::new(8);
        let mut cases: Vec<Vec<u32>> = vec![vec![0], vec![u32::MAX; 5], vec![300; 17]];
        for _ in 0..300 {
            let n = 1 + rng.below(300);
            cases.push(
                (0..n)
                    .map(|_| {
                        let bytes = 1 + rng.below(4) as u32;
                        rng.next_u64() as u32 >> (32 - 8 * bytes)
                    })
                    .collect(),
            );
        }
        for xs in cases {
            let mut b = Vec::new();
            g8iu_encode(&xs, &mut b);
            let enc_len = b.len();
            b.extend_from_slice(&[0; 16]);
            let mut out = vec![u32::MAX; xs.len() + 8];
            assert_eq!(g8iu_decode_scalar(&b, xs.len(), &mut out), enc_len);
            assert_eq!(&out[..xs.len()], &xs[..]);
            #[cfg(target_arch = "x86_64")]
            if std::arch::is_x86_feature_detected!("ssse3") {
                out.fill(u32::MAX);
                assert_eq!(
                    unsafe { g8iu_decode_ssse3(&b, xs.len(), &mut out) },
                    enc_len
                );
                assert_eq!(&out[..xs.len()], &xs[..]);
            }
        }
    }
}
