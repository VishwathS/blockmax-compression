//! `ParkerHybridRepro` and its variants: groups of 256 values, each stored either
//! SIMDBP-packed (dense) or as a list of `(u8 position, u8 value)` pairs (sparse),
//! whichever is smaller; random access through per-group offsets.
//!
//! **This is OUR reconstruction from Parker's verbal description (Nov 12 meeting), not
//! his code.** Details he didn't specify were filled in as follows:
//!
//! ```text
//! offsets: u32 × G   word index (into the payload) where group g's data starts
//! headers: u8  × G   0..=8  → dense, packed at that bit width (0 = all zero, no data)
//!                    9..=255 → sparse, (header − 8) pairs
//! payload: u16 words
//!   dense group  : width × 16 words, Parker's AVX2 SIMDBP layout (16 lanes)
//!   sparse group : [mask word, only with MASK] then one word per nonzero value:
//!                  low byte = position in the group (0..=255), high byte = value;
//!                  sorted by position
//! ```
//!
//! A group is sparse when it has `k >= 1` nonzeros, `k <= sparse_max`, and the pairs
//! (plus the mask word, if any) take strictly fewer bytes than the packed group
//! (`2k (+2) < 32 × width`). So `k <= 127` and the header always fits in a byte.
//! The last group is zero-padded to 256 values before packing, as in SIMDBP.
//!
//! Variants (const generics, so each variant's hot loop is compiled on its own):
//! - `MASK`: a sparse group starts with a 16-bit mask, bit `s` set if window `s` (values
//!   `16s .. 16s + 16` of the group) has any nonzero. An empty window returns zeros
//!   without reading the pairs.
//! - `BRANCHLESS`: a sparse window is found with two fixed-step binary searches over the
//!   sorted positions (start and end of the window), then the pairs in between are
//!   copied with no per-pair test. Without it, the pairs are scanned from the start of
//!   the group until a position past the window.
//! - `sparse_max` (field): the largest pair count allowed in a sparse group
//!   (`usize::MAX` = no limit). Used for the threshold sweep.

use crate::lab::{LabCodec, Parts, WINDOW, bit_width};
use crate::simdbp::Kernel;

/// Values per group (256 = one AVX2 SIMDBP group).
pub const GL: usize = 256;
/// SIMDBP lanes for 256-value groups.
const STRIDE: usize = 16;
/// Header values above this mean "sparse".
const MAX_DENSE_HEADER: u8 = 8;

/// The hybrid codec. `ParkerHybridRepro` = `Hybrid::<false, false>::unlimited()`.
#[derive(Clone, Copy, Debug)]
pub struct Hybrid<const MASK: bool, const BRANCHLESS: bool> {
    /// Largest number of pairs a sparse group may have (`usize::MAX` = no limit).
    pub sparse_max: usize,
}

pub type ParkerHybridRepro = Hybrid<false, false>;
pub type HybridMask = Hybrid<true, false>;
pub type HybridBranchless = Hybrid<false, true>;
pub type HybridMaskBranchless = Hybrid<true, true>;

impl<const MASK: bool, const BRANCHLESS: bool> Hybrid<MASK, BRANCHLESS> {
    /// No limit on sparse groups (pick whichever form is smaller).
    pub const fn unlimited() -> Self {
        Hybrid {
            sparse_max: usize::MAX,
        }
    }

    pub const fn with_sparse_max(sparse_max: usize) -> Self {
        Hybrid { sparse_max }
    }
}

/// An encoded hybrid row.
pub struct HybridRow {
    n: usize,
    offsets: Vec<u32>,
    headers: Vec<u8>,
    payload: Vec<u16>,
    /// Payload words in dense groups (for the size breakdown).
    dense_words: usize,
    kernel: Kernel,
}

impl HybridRow {
    /// Number of groups stored sparse (diagnostics / tests).
    pub fn sparse_groups(&self) -> usize {
        self.headers
            .iter()
            .filter(|&&h| h > MAX_DENSE_HEADER)
            .count()
    }

    pub fn headers(&self) -> &[u8] {
        &self.headers
    }
}

/// First index `i` in `pairs` (sorted by low byte) whose position is `>= x`.
/// The number of steps depends only on `pairs.len()`, never on the data, and each step
/// is a conditional move rather than a jump (Khuong & Morin's branch-free search).
#[inline]
pub fn lower_bound_pos(pairs: &[u16], x: u16) -> usize {
    let mut n = pairs.len();
    if n == 0 {
        return 0;
    }
    let mut base = 0usize;
    while n > 1 {
        let half = n / 2;
        // Moves `base` forward when the probe is still below x.
        base = if (pairs[base + half] & 0xFF) < x {
            base + half
        } else {
            base
        };
        n -= half;
    }
    base + usize::from((pairs[base] & 0xFF) < x)
}

impl<const MASK: bool, const BRANCHLESS: bool> LabCodec for Hybrid<MASK, BRANCHLESS> {
    type Row = HybridRow;

    fn name(&self) -> String {
        let base = match (MASK, BRANCHLESS) {
            (false, false) => "ParkerHybridRepro",
            (true, false) => "Hybrid+Mask",
            (false, true) => "Hybrid+Branchless",
            (true, true) => "Hybrid+Mask+Branchless",
        };
        if self.sparse_max == usize::MAX {
            base.to_string()
        } else {
            format!("{base}_T{}", self.sparse_max)
        }
    }

    fn encode(&self, values: &[u8]) -> HybridRow {
        let kernel = Kernel::best(STRIDE);
        let n_groups = values.len().div_ceil(GL);
        let mut row = HybridRow {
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
            // Copy the group, zero-padded to 256 values.
            group.fill(0);
            for (g, &v) in group.iter_mut().zip(chunk) {
                *g = u16::from(v);
            }
            let max = group.iter().copied().max().unwrap_or(0);
            let width = bit_width(max);
            let k = group.iter().filter(|&&v| v != 0).count();
            let dense_bytes = 2 * width * STRIDE;
            let sparse_bytes = 2 * k + if MASK { 2 } else { 0 };

            row.offsets.push(
                u32::try_from(row.payload.len()).expect("hybrid row payload over 2^32 words"),
            );
            if k >= 1 && k <= self.sparse_max && sparse_bytes < dense_bytes {
                // Sparse: k < 128 because 2k < 32 × 8.
                row.headers.push(MAX_DENSE_HEADER + k as u8);
                if MASK {
                    let mut mask = 0u16;
                    for (i, &v) in group.iter().enumerate() {
                        if v != 0 {
                            mask |= 1 << (i / WINDOW);
                        }
                    }
                    row.payload.push(mask);
                }
                for (i, &v) in group.iter().enumerate() {
                    if v != 0 {
                        row.payload.push(i as u16 | (v << 8));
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
        row
    }

    fn len(&self, row: &HybridRow) -> usize {
        row.n
    }

    fn parts(&self, row: &HybridRow) -> Parts {
        // A mask word (one per sparse group, MASK only) is metadata, not a pair.
        let mask_words = if MASK { row.sparse_groups() } else { 0 };
        Parts {
            meta: 4 * row.offsets.len() + row.headers.len() + 2 * mask_words,
            dense: 2 * row.dense_words,
            sparse: 2 * (row.payload.len() - row.dense_words - mask_words),
        }
    }

    #[inline]
    fn decode_window(&self, row: &HybridRow, window: usize, out: &mut [u16; WINDOW]) {
        let g = window / (GL / WINDOW); // 16 windows per group
        let slot = window % (GL / WINDOW);
        out.fill(0);
        let h = row.headers[g];
        if h == 0 {
            return; // all-zero group
        }
        let off = row.offsets[g] as usize;
        if h <= MAX_DENSE_HEADER {
            // Dense: unpack the whole group (as SIMDBP does), keep 16 values.
            let width = usize::from(h);
            let mut buf = [0u16; GL];
            row.kernel.unpack(
                STRIDE,
                width,
                &row.payload[off..off + width * STRIDE],
                &mut buf,
            );
            out.copy_from_slice(&buf[slot * WINDOW..(slot + 1) * WINDOW]);
            return;
        }
        let k = usize::from(h - MAX_DENSE_HEADER);
        let mut p = off;
        if MASK {
            let mask = row.payload[p];
            p += 1;
            if (mask >> slot) & 1 == 0 {
                return; // nothing in this window
            }
        }
        let pairs = &row.payload[p..p + k];
        if BRANCHLESS {
            let lo = lower_bound_pos(pairs, (slot * WINDOW) as u16);
            let hi = lower_bound_pos(pairs, ((slot + 1) * WINDOW) as u16);
            for &pw in &pairs[lo..hi] {
                out[usize::from(pw & 0x0F)] = pw >> 8;
            }
        } else {
            for &pw in pairs {
                let window_of_pair = usize::from((pw & 0xFF) >> 4);
                if window_of_pair == slot {
                    out[usize::from(pw & 0x0F)] = pw >> 8;
                } else if window_of_pair > slot {
                    break; // sorted: no later pair can be in this window
                }
            }
        }
    }

    fn decode_all(&self, row: &HybridRow, out: &mut [u16]) {
        assert_eq!(out.len(), row.n);
        let mut buf = [0u16; GL];
        for (g, chunk) in out.chunks_mut(GL).enumerate() {
            let h = row.headers[g];
            let off = row.offsets[g] as usize;
            if h == 0 {
                chunk.fill(0);
            } else if h <= MAX_DENSE_HEADER {
                let width = usize::from(h);
                let words = &row.payload[off..off + width * STRIDE];
                if chunk.len() == GL {
                    row.kernel.unpack(STRIDE, width, words, chunk);
                } else {
                    row.kernel.unpack(STRIDE, width, words, &mut buf);
                    chunk.copy_from_slice(&buf[..chunk.len()]);
                }
            } else {
                chunk.fill(0);
                let k = usize::from(h - MAX_DENSE_HEADER);
                let p = off + usize::from(MASK);
                for &pw in &row.payload[p..p + k] {
                    // Positions past a partial last group can't occur (padding is 0).
                    chunk[usize::from(pw & 0xFF)] = pw >> 8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lower_bound_matches_partition_point() {
        // Every sorted position list up to length 9 drawn from a small range, every x.
        let mut lists: Vec<Vec<u16>> = vec![vec![]];
        for len in 1..=9u16 {
            lists.push((0..len).map(|i| i * 3).collect());
            lists.push((0..len).map(|i| i * 29 + 1).collect());
            lists.push((0..len).map(|i| 255 - (len - 1 - i)).collect());
        }
        for l in &lists {
            // Put a value in the high byte to check it is ignored.
            let pairs: Vec<u16> = l.iter().map(|&p| p | (0xAB << 8)).collect();
            for x in 0..=256u16 {
                let want = l.partition_point(|&p| p < x);
                assert_eq!(lower_bound_pos(&pairs, x), want, "{l:?} x={x}");
            }
        }
    }
}
