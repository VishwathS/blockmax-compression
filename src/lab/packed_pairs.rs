//! M3: compressed pairs inside the sparse groups of the threshold hybrid (T32).
//!
//! `ParkerHybridRepro_T32` stores a sparse group as one u16 word per nonzero
//! (`pos | value << 8`). Here the same group is stored as a small bit stream:
//! gap-coded positions plus bit-packed values, choosing per group between
//!
//! - **fixed**: every gap at one width `gw`, every `value - 1` at one width `vw`;
//! - **pfor**: gaps at a smaller width `b`, plus a list of exceptions (gap index, high
//!   `gw - b` bits) for the gaps that don't fit; values as in fixed.
//!
//! whichever takes fewer u16 words (ties: fixed). If neither is smaller than the plain
//! pairs (one word per pair, e.g. k = 1 or 2), the group keeps the plain pairs.
//! Gaps: `g0 = pos0`, `gi = pos_i - pos_{i-1} - 1`. The per-group u32 offsets of the
//! hybrid are unchanged, so random access to a group is unchanged; a group is decoded
//! whole into the 256-value buffer on first touch. The header byte tells the forms apart:
//!
//! ```text
//! header byte      0 = empty, 1..=8 = dense at that width,
//!                  9..=135 = plain pairs, k = h - 8 (as ParkerHybridRepro),
//!                  136..=255 = packed, k = h - 135 (k <= 120)
//! packed bit stream (LSB first, starting at the group's first word)
//!                  4 bits gw (fixed) or b (pfor) | 4 bits vw | 1 bit mode (1 = pfor)
//!                  pfor only: 7 bits number of exceptions | 4 bits hw = gw - b
//!                  k gaps × (gw | b) bits
//!                  pfor only: n_exc × (7-bit gap index, hw high bits)
//!                  k × vw bits of value - 1
//! ```
//!
//! Decoding reads 4 words (one u64) at a time, so a row must have at least 3 readable
//! words after its last group (the hp-lab T blob has 16 zero words, the lab row 4).

use crate::lab::hybrid::GL;
use crate::lab::{GROUP, LabCodec, Parts, WINDOW, bit_width, prefetch_ptr};
use crate::simdbp::Kernel;

/// Readable words a decoder may touch past the end of the last group's data.
pub const PAD_WORDS: usize = 3;
const STRIDE: usize = 16;
const MAX_DENSE_HEADER: u8 = 8;
/// Exception index width (k <= 127).
const IDX_BITS: usize = 7;
/// Header bytes above this are packed groups (k = h - PACKED_BASE).
pub const PACKED_BASE: u8 = 135;
/// Largest k a packed group may have.
pub const PACKED_MAX_K: usize = 255 - PACKED_BASE as usize;

/// Which layout a sparse group got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Fixed,
    Pfor,
}

/// The cheapest layout of a sparse group: (words, mode, gap width written, gw).
pub fn plan(vals: &[u16; GL]) -> (usize, Mode, usize, usize) {
    let (gaps, k, maxv) = gaps_of(vals);
    plan_from(&gaps[..k], maxv)
}

fn gaps_of(vals: &[u16; GL]) -> ([u16; GL], usize, u16) {
    let mut gaps = [0u16; GL];
    let (mut k, mut prev, mut maxv) = (0usize, -1i32, 0u16);
    for (i, &v) in vals.iter().enumerate() {
        if v != 0 {
            gaps[k] = (i as i32 - prev - 1) as u16;
            prev = i as i32;
            k += 1;
            maxv = maxv.max(v);
        }
    }
    (gaps, k, maxv)
}

fn plan_from(gaps: &[u16], maxv: u16) -> (usize, Mode, usize, usize) {
    let k = gaps.len();
    assert!((1..=127).contains(&k), "sparse group with {k} pairs");
    let gw = bit_width(gaps.iter().copied().max().unwrap_or(0));
    let vw = bit_width(maxv - 1);
    let fixed = (9 + k * (gw + vw)).div_ceil(16);
    let mut best = (fixed, Mode::Fixed, gw, gw);
    for b in 0..gw {
        let n_exc = gaps.iter().filter(|&&g| usize::from(g) >= 1 << b).count();
        let words = (20 + k * b + n_exc * (IDX_BITS + gw - b) + k * vw).div_ceil(16);
        if words < best.0 {
            best = (words, Mode::Pfor, b, gw);
        }
    }
    best
}

struct Bits<'a> {
    out: &'a mut Vec<u16>,
    start: usize,
    len: usize,
}

impl Bits<'_> {
    fn push(&mut self, v: usize, width: usize) {
        debug_assert!(width <= 16 && v < (1 << width).max(1));
        for i in 0..width {
            let p = self.len + i;
            let w = self.start + p / 16;
            while self.out.len() <= w {
                self.out.push(0);
            }
            self.out[w] |= (((v >> i) & 1) as u16) << (p % 16);
        }
        self.len += width;
    }
}

/// Words of the packed form, or usize::MAX if k is too large to pack (k > PACKED_MAX_K).
pub fn plan_words(vals: &[u16; GL], k: usize) -> usize {
    if k > PACKED_MAX_K {
        usize::MAX
    } else {
        plan(vals).0
    }
}

/// Appends the packed form of a sparse group (1..=127 nonzeros, values < 256) to `out`;
/// returns the number of words written (= `plan(vals).0`).
pub fn encode_sparse(vals: &[u16; GL], out: &mut Vec<u16>) -> usize {
    let (gaps, k, maxv) = gaps_of(vals);
    assert!(maxv < 256, "values must fit in 8 bits");
    let (words, mode, b, gw) = plan_from(&gaps[..k], maxv);
    let vw = bit_width(maxv - 1);
    let start = out.len();
    let exc: Vec<usize> = (0..k).filter(|&i| usize::from(gaps[i]) >= 1 << b).collect();
    let mut bits = Bits { start, out, len: 0 };
    bits.push(b, 4);
    bits.push(vw, 4);
    bits.push(usize::from(mode == Mode::Pfor), 1);
    if mode == Mode::Pfor {
        bits.push(exc.len(), IDX_BITS);
        bits.push(gw - b, 4);
    }
    for &g in &gaps[..k] {
        bits.push(usize::from(g) & ((1 << b) - 1), b);
    }
    if mode == Mode::Pfor {
        for &i in &exc {
            bits.push(i, IDX_BITS);
            bits.push(usize::from(gaps[i]) >> b, gw - b);
        }
    }
    for &v in vals.iter().filter(|&&v| v != 0) {
        bits.push(usize::from(v - 1), vw);
    }
    let n_stream = bits.len.div_ceil(16);
    out.resize(start + n_stream, 0);
    assert_eq!(out.len() - start, words, "plan and encoder disagree");
    words
}

#[inline(always)]
fn read(w: &[u16], bit: usize, width: usize) -> usize {
    let i = bit >> 4;
    debug_assert!(i + 4 <= w.len(), "packed group read past the padding");
    // SAFETY: callers guarantee PAD_WORDS readable words after the group (checked in debug).
    let x = unsafe { std::ptr::read_unaligned(w.as_ptr().add(i) as *const u64) };
    ((x >> (bit & 15)) & ((1u64 << width) - 1)) as usize
}

/// Decodes a packed sparse group with `k` pairs into `buf` (all 256 values; zeros elsewhere).
/// `w` starts at the group's first word and must extend PAD_WORDS words past its data.
#[inline(always)]
pub fn decode_sparse(w: &[u16], k: usize, buf: &mut [u16; GL]) {
    *buf = [0; GL];
    let h = read(w, 0, 20);
    let (b, vw, pfor) = (h & 15, (h >> 4) & 15, (h >> 8) & 1);
    let mut gaps = [0u16; 128];
    let bit = if pfor == 1 { 20 } else { 9 };
    let vbit0 = if pfor == 1 {
        let (n_exc, hw) = ((h >> 9) & 0x7F, (h >> 16) & 15);
        for (i, g) in gaps.iter_mut().enumerate().take(k) {
            *g = read(w, bit + i * b, b) as u16;
        }
        let mut eb = bit + k * b;
        for _ in 0..n_exc {
            let idx = read(w, eb, IDX_BITS);
            gaps[idx & 127] |= (read(w, eb + IDX_BITS, hw) << b) as u16;
            eb += IDX_BITS + hw;
        }
        eb
    } else {
        bit + k * b
    };
    let mut p = usize::MAX;
    let mut vb = vbit0;
    if pfor == 1 {
        for &g in &gaps[..k] {
            p = p.wrapping_add(usize::from(g) + 1);
            buf[p & 255] = read(w, vb, vw) as u16 + 1;
            vb += vw;
        }
    } else {
        let mut gb = bit;
        for _ in 0..k {
            p = p.wrapping_add(read(w, gb, b) + 1);
            buf[p & 255] = read(w, vb, vw) as u16 + 1;
            gb += b;
            vb += vw;
        }
    }
}

/// The threshold hybrid with packed sparse groups. A group is sparse if it has
/// `1..=sparse_max` nonzeros and its packed form takes fewer words than the dense group.
#[derive(Clone, Copy, Debug)]
pub struct HybridPacked {
    pub sparse_max: usize,
}

pub struct HybridPackedRow {
    n: usize,
    offsets: Vec<u32>,
    headers: Vec<u8>,
    payload: Vec<u16>,
    dense_words: usize,
    kernel: Kernel,
}

impl HybridPackedRow {
    pub fn headers(&self) -> &[u8] {
        &self.headers
    }
}

impl LabCodec for HybridPacked {
    type Row = HybridPackedRow;

    fn name(&self) -> String {
        if self.sparse_max == usize::MAX {
            "HybridPacked".into()
        } else {
            format!("HybridPacked_T{}", self.sparse_max)
        }
    }

    fn encode(&self, values: &[u8]) -> HybridPackedRow {
        let kernel = Kernel::best(STRIDE);
        let n_groups = values.len().div_ceil(GL);
        let mut row = HybridPackedRow {
            n: values.len(),
            offsets: Vec::with_capacity(n_groups),
            headers: Vec::with_capacity(n_groups),
            payload: Vec::new(),
            dense_words: 0,
            kernel,
        };
        let mut group = [0u16; GL];
        let mut packed = [0u16; 8 * STRIDE];
        for chunk in values.chunks(GL) {
            group.fill(0);
            for (g, &v) in group.iter_mut().zip(chunk) {
                *g = u16::from(v);
            }
            let width = bit_width(group.iter().copied().max().unwrap_or(0));
            let k = group.iter().filter(|&&v| v != 0).count();
            row.offsets
                .push(u32::try_from(row.payload.len()).expect("payload < 2^32 words"));
            if k >= 1 && k <= self.sparse_max && k.min(plan_words(&group, k)) < STRIDE * width {
                if plan_words(&group, k) < k {
                    row.headers.push(PACKED_BASE + k as u8);
                    encode_sparse(&group, &mut row.payload);
                } else {
                    row.headers.push(MAX_DENSE_HEADER + k as u8);
                    for (i, &v) in group.iter().enumerate() {
                        if v != 0 {
                            row.payload.push(i as u16 | (v << 8));
                        }
                    }
                }
            } else {
                row.headers.push(width as u8);
                if width > 0 {
                    let words = &mut packed[..width * STRIDE];
                    kernel.pack(STRIDE, width, &group, words);
                    row.payload.extend_from_slice(words);
                    row.dense_words += words.len();
                }
            }
        }
        row.payload.extend_from_slice(&[0; PAD_WORDS + 1]);
        row
    }

    fn len(&self, row: &HybridPackedRow) -> usize {
        row.n
    }

    fn parts(&self, row: &HybridPackedRow) -> Parts {
        Parts {
            meta: 4 * row.offsets.len() + row.headers.len(),
            dense: 2 * row.dense_words,
            sparse: 2 * (row.payload.len() - PAD_WORDS - 1 - row.dense_words),
        }
    }

    fn decode_window(&self, row: &HybridPackedRow, window: usize, out: &mut [u16; WINDOW]) {
        let mut buf = [0u16; GROUP];
        let per = GROUP / WINDOW;
        self.decode_group(row, window / per, &mut buf);
        let s = window % per;
        out.copy_from_slice(&buf[s * WINDOW..(s + 1) * WINDOW]);
    }

    fn decode_all(&self, row: &HybridPackedRow, out: &mut [u16]) {
        assert_eq!(out.len(), row.n);
        let mut buf = [0u16; GROUP];
        for (g, chunk) in out.chunks_mut(GL).enumerate() {
            self.decode_group(row, g, &mut buf);
            chunk.copy_from_slice(&buf[..chunk.len()]);
        }
    }

    #[inline]
    fn decode_group(&self, row: &HybridPackedRow, g: usize, out: &mut [u16; GROUP]) {
        let Some(&h) = row.headers.get(g) else {
            out.fill(0);
            return;
        };
        let off = row.offsets[g] as usize;
        if h == 0 {
            out.fill(0);
        } else if h <= MAX_DENSE_HEADER {
            let width = usize::from(h);
            row.kernel
                .unpack(STRIDE, width, &row.payload[off..off + width * STRIDE], out);
        } else if h > PACKED_BASE {
            decode_sparse(&row.payload[off..], usize::from(h - PACKED_BASE), out);
        } else {
            out.fill(0);
            let k = usize::from(h - MAX_DENSE_HEADER);
            for &pw in &row.payload[off..off + k] {
                out[usize::from(pw & 0xFF)] = pw >> 8;
            }
        }
    }

    #[inline]
    fn prefetch_group(&self, row: &HybridPackedRow, g: usize) {
        if let Some(&off) = row.offsets.get(g) {
            prefetch_ptr(row.payload.as_ptr().wrapping_add(off as usize));
        }
    }

    const HAS_PREFETCH: bool = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::hybrid::ParkerHybridRepro;

    fn rng(seed: u64) -> impl FnMut() -> u64 {
        let mut x = seed;
        move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        }
    }

    #[test]
    fn m3_every_sparse_group_roundtrips() {
        let mut next = rng(0x5EED_1234_ABCD);
        let mut modes = [0usize; 2];
        for k in 1..=127usize {
            for trial in 0..40 {
                let mut g = [0u16; GL];
                let mut placed = 0;
                // trial % 4: uniform / clustered / one huge gap / max values
                while placed < k {
                    let p = match trial % 4 {
                        1 => ((next() % 64) + if placed % 2 == 0 { 0 } else { 180 }) as usize % GL,
                        2 if placed == 0 => 255,
                        _ => (next() % 256) as usize,
                    };
                    if g[p] == 0 {
                        g[p] = if trial % 4 == 3 {
                            255
                        } else {
                            (next() % 255 + 1) as u16
                        };
                        placed += 1;
                    }
                }
                let mut out = vec![0xFFFFu16; 3];
                let n = encode_sparse(&g, &mut out);
                assert_eq!(n, plan(&g).0);
                assert!(n <= k + 1, "packed {n} words > raw pairs {k} + 1");
                modes[(plan(&g).1 == Mode::Pfor) as usize] += 1;
                out.extend_from_slice(&[0; PAD_WORDS]);
                let mut buf = [7u16; GL];
                decode_sparse(&out[3..], k, &mut buf);
                assert_eq!(buf, g, "k {k} trial {trial}");
            }
        }
        assert!(modes[0] > 0 && modes[1] > 0, "both modes used: {modes:?}");
    }

    #[test]
    fn m3_row_matches_input_and_is_smaller_than_t32() {
        let mut next = rng(42);
        let mut v = vec![0u8; 256 * 300 + 77];
        for (i, x) in v.iter_mut().enumerate() {
            let g = i / 256;
            let dens = match g % 5 {
                0 => 0,
                1 => 2,
                2 => 12,
                3 => 60,
                _ => 255,
            };
            if (next() % 256) < dens {
                *x = (next() % 255 + 1) as u8;
            }
        }
        for t in [8usize, 32, 64, usize::MAX] {
            let c = HybridPacked { sparse_max: t };
            let row = c.encode(&v);
            let mut out = vec![0u16; v.len()];
            c.decode_all(&row, &mut out);
            assert!(
                out.iter().zip(&v).all(|(&o, &x)| o == u16::from(x)),
                "t {t}"
            );
            let mut buf = [0u16; GROUP];
            for g in (0..v.len().div_ceil(GL)).rev() {
                c.decode_group(&row, g, &mut buf);
                for (i, &got) in buf.iter().enumerate() {
                    assert_eq!(got, u16::from(*v.get(g * GL + i).unwrap_or(&0)));
                }
            }
            let t32 = ParkerHybridRepro::with_sparse_max(t);
            let r = t32.encode(&v);
            let (a, b) = (c.stored_bytes(&row), t32.stored_bytes(&r));
            assert!(
                a <= b && (t < 32 || a < b),
                "t {t}: packed {a} vs plain {b}"
            );
        }
    }
}
