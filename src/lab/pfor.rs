//! `PFor256`: a PFor-style ("patched frame of reference") baseline on 256-value groups.
//!
//! Each group picks a bit width `b` (0..=8). Every value's low `b` bits are
//! SIMDBP-packed (Parker's AVX2 layout, `b × 16` u16 words); values that don't fit in
//! `b` bits are **exceptions**, stored after the packed words as one u16 each
//! (low byte = position, high byte = the full value), sorted by position. `b` is chosen
//! to minimise `32b + 2 × exceptions(b)` bytes (ties → fewer exceptions).
//!
//! The hybrid is the special case where `b` is either 0 (all nonzeros are exceptions =
//! sparse pairs) or the group's full width (no exceptions = dense), so PFor's size is
//! never larger than the hybrid's payload; the price is a patch step on every read.
//!
//! ```text
//! offsets: u32 × G   word index where group g's data starts
//! headers: u16 × G   b | (exceptions << 4)        (exceptions <= 256)
//! payload: u16 words [b × 16 packed low bits][exceptions, one word each]
//! ```

use crate::lab::{LabCodec, Parts, WINDOW, bit_width};
use crate::simdbp::Kernel;

const GL: usize = 256;
const STRIDE: usize = 16;

#[derive(Clone, Copy, Debug, Default)]
pub struct PFor256;

pub struct PForRow {
    n: usize,
    offsets: Vec<u32>,
    headers: Vec<u16>,
    payload: Vec<u16>,
    dense_words: usize,
    kernel: Kernel,
}

/// Best `b` for one group: minimises bytes = 32b + 2 × #(values >= 2^b).
fn choose_width(group: &[u16; GL]) -> (usize, usize) {
    // count_at_least[w] = number of values whose bit width is >= w.
    let mut by_width = [0usize; 9];
    for &v in group {
        by_width[bit_width(v)] += 1;
    }
    let mut best = (usize::MAX, 0usize, 0usize); // (bytes, b, exceptions)
    for b in 0..=8 {
        let exceptions: usize = by_width[b + 1..].iter().sum();
        let bytes = 2 * STRIDE * b + 2 * exceptions;
        // Strictly smaller wins; on a tie, fewer exceptions wins (a larger b).
        if bytes < best.0 || (bytes == best.0 && exceptions < best.2) {
            best = (bytes, b, exceptions);
        }
    }
    (best.1, best.2)
}

impl LabCodec for PFor256 {
    type Row = PForRow;

    fn name(&self) -> String {
        "PFor256".into()
    }

    fn encode(&self, values: &[u8]) -> PForRow {
        let kernel = Kernel::best(STRIDE);
        let n_groups = values.len().div_ceil(GL);
        let mut row = PForRow {
            n: values.len(),
            offsets: Vec::with_capacity(n_groups),
            headers: Vec::with_capacity(n_groups),
            payload: Vec::new(),
            dense_words: 0,
            kernel,
        };
        let mut group = [0u16; GL];
        let mut lows = [0u16; GL];
        let mut packed = [0u16; 8 * STRIDE];
        for chunk in values.chunks(GL) {
            group.fill(0);
            for (g, &v) in group.iter_mut().zip(chunk) {
                *g = u16::from(v);
            }
            let (b, exceptions) = choose_width(&group);
            row.offsets
                .push(u32::try_from(row.payload.len()).expect("PFor row over 2^32 words"));
            row.headers.push(b as u16 | ((exceptions as u16) << 4));
            if b > 0 {
                let mask = (1u16 << b) - 1;
                for (l, &v) in lows.iter_mut().zip(&group) {
                    *l = v & mask;
                }
                let words = &mut packed[..b * STRIDE];
                kernel.pack(STRIDE, b, &lows, words);
                row.payload.extend_from_slice(words);
                row.dense_words += words.len();
            }
            for (i, &v) in group.iter().enumerate() {
                if bit_width(v) > b {
                    row.payload.push(i as u16 | (v << 8));
                }
            }
        }
        row
    }

    fn len(&self, row: &PForRow) -> usize {
        row.n
    }

    fn parts(&self, row: &PForRow) -> Parts {
        Parts {
            meta: 4 * row.offsets.len() + 2 * row.headers.len(),
            dense: 2 * row.dense_words,
            sparse: 2 * (row.payload.len() - row.dense_words),
        }
    }

    #[inline]
    fn decode_window(&self, row: &PForRow, window: usize, out: &mut [u16; WINDOW]) {
        let g = window / (GL / WINDOW);
        let slot = window % (GL / WINDOW);
        let h = row.headers[g];
        let b = usize::from(h & 0xF);
        let exceptions = usize::from(h >> 4);
        let off = row.offsets[g] as usize;
        if b > 0 {
            let mut buf = [0u16; GL];
            row.kernel
                .unpack(STRIDE, b, &row.payload[off..off + b * STRIDE], &mut buf);
            out.copy_from_slice(&buf[slot * WINDOW..(slot + 1) * WINDOW]);
        } else {
            out.fill(0);
        }
        let e = off + b * STRIDE;
        for &pw in &row.payload[e..e + exceptions] {
            let w = usize::from((pw & 0xFF) >> 4);
            if w == slot {
                out[usize::from(pw & 0x0F)] = pw >> 8; // full value replaces the low bits
            } else if w > slot {
                break;
            }
        }
    }

    fn decode_all(&self, row: &PForRow, out: &mut [u16]) {
        assert_eq!(out.len(), row.n);
        let mut buf = [0u16; GL];
        for (g, chunk) in out.chunks_mut(GL).enumerate() {
            let h = row.headers[g];
            let b = usize::from(h & 0xF);
            let exceptions = usize::from(h >> 4);
            let off = row.offsets[g] as usize;
            if b > 0 {
                row.kernel
                    .unpack(STRIDE, b, &row.payload[off..off + b * STRIDE], &mut buf);
            } else {
                buf.fill(0);
            }
            let e = off + b * STRIDE;
            for &pw in &row.payload[e..e + exceptions] {
                buf[usize::from(pw & 0xFF)] = pw >> 8;
            }
            chunk.copy_from_slice(&buf[..chunk.len()]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn width_choice_examples() {
        let mut g = [0u16; GL];
        assert_eq!(choose_width(&g), (0, 0)); // empty
        g[5] = 200;
        assert_eq!(choose_width(&g), (0, 1)); // one exception (2 B) beats 256 B
        let mut d = [3u16; GL];
        assert_eq!(choose_width(&d), (2, 0)); // all fit in 2 bits
        d[0] = 255;
        assert_eq!(choose_width(&d), (2, 1)); // 64 + 2 B beats 256 B
    }
}
