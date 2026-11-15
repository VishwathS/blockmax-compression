//! Baseline lab codecs: `Raw` (one byte per value) and SIMDBP (Parker's format, via
//! the crate's byte-exact port).
//!
//! For SIMDBP the stored bytes are exactly `SimdBp::<STRIDE>::encode`'s output. At load
//! time the row is turned into `u16` words and the start of every group is found once
//! (like Parker's `Decompressor::init`); those starts live in memory only and are not
//! counted as stored bytes. A window is read the way Parker's search does it: unpack the
//! whole group that holds it, then take 16 values. Unpacking reads straight from the
//! stored words (no copy), so the timing is the kernel plus a 16-value copy.

use crate::random_access::RandomAccessCodec;
use crate::simdbp::{Kernel, SimdBp};

/// Largest group the lab's SIMDBP rows support (256 = AVX2). The scratch buffer is
/// this size for every codec on the bench, so all pay the same zero-fill per window.
const BUF: usize = 256;
use crate::{BlockCodec, lab::GROUP, lab::LabCodec, lab::Parts, lab::WINDOW, lab::prefetch_ptr};

/// One byte per value; a window is a 16-byte copy.
#[derive(Clone, Copy, Debug, Default)]
pub struct LabRaw;

impl LabCodec for LabRaw {
    type Row = Vec<u8>;

    fn name(&self) -> String {
        "Raw".into()
    }

    fn encode(&self, values: &[u8]) -> Vec<u8> {
        values.to_vec()
    }

    fn len(&self, row: &Vec<u8>) -> usize {
        row.len()
    }

    fn parts(&self, row: &Vec<u8>) -> Parts {
        Parts {
            meta: 0,
            dense: row.len(),
            sparse: 0,
        }
    }

    fn decode_window(&self, row: &Vec<u8>, window: usize, out: &mut [u16; WINDOW]) {
        let start = window * WINDOW;
        let end = (start + WINDOW).min(row.len());
        let src = &row[start..end];
        if src.len() == WINDOW {
            // Common case: a full window. Fixed length lets the compiler vectorize.
            for (o, &v) in out.iter_mut().zip(src) {
                *o = u16::from(v);
            }
        } else {
            out.fill(0);
            for (o, &v) in out.iter_mut().zip(src) {
                *o = u16::from(v);
            }
        }
    }

    fn decode_all(&self, row: &Vec<u8>, out: &mut [u16]) {
        assert_eq!(out.len(), row.len());
        for (o, &v) in out.iter_mut().zip(row) {
            *o = u16::from(v);
        }
    }

    fn decode_group(&self, row: &Vec<u8>, g: usize, out: &mut [u16; GROUP]) {
        let start = (g * GROUP).min(row.len());
        let src = &row[start..(start + GROUP).min(row.len())];
        if src.len() == GROUP {
            for (o, &v) in out.iter_mut().zip(src) {
                *o = u16::from(v);
            }
        } else {
            out.fill(0);
            for (o, &v) in out.iter_mut().zip(src) {
                *o = u16::from(v);
            }
        }
    }
}

/// Parker's SIMDBP with `STRIDE` lanes (8 → groups of 128, 16 → groups of 256).
#[derive(Clone, Copy, Debug, Default)]
pub struct LabSimdBp<const STRIDE: usize>;

pub type LabSimdBp128 = LabSimdBp<8>;
pub type LabSimdBp256 = LabSimdBp<16>;

/// An encoded SIMDBP row as the bench reads it.
pub struct SimdBpRow {
    n: usize,
    /// Size of the stored row (headers + group data), in bytes.
    stored: usize,
    /// Size of the metablock headers, in bytes.
    header_bytes: usize,
    /// The stored bytes viewed as little-endian u16 words (Parker keeps a `Vec<u16>`).
    words: Vec<u16>,
    /// IN MEMORY ONLY: word index where each group's data starts, plus the end.
    starts: Vec<u32>,
    kernel: Kernel,
}

impl<const STRIDE: usize> LabSimdBp<STRIDE> {
    const GL: usize = 16 * STRIDE;
    const FITS: () = assert!(16 * STRIDE <= BUF, "LabSimdBp supports groups of up to 256");

    /// Unpacks group `g` of `row` into `buf[..GL]`.
    #[inline]
    fn unpack(row: &SimdBpRow, g: usize, buf: &mut [u16; BUF]) {
        let (s, e) = (row.starts[g] as usize, row.starts[g + 1] as usize);
        let width = (e - s) / STRIDE;
        if width == 0 {
            buf[..Self::GL].fill(0);
        } else {
            row.kernel
                .unpack(STRIDE, width, &row.words[s..e], &mut buf[..Self::GL]);
        }
    }
}

impl<const STRIDE: usize> LabCodec for LabSimdBp<STRIDE> {
    type Row = SimdBpRow;

    fn name(&self) -> String {
        format!("SimdBp{}", 16 * STRIDE)
    }

    fn encode(&self, values: &[u8]) -> SimdBpRow {
        let () = Self::FITS;
        let as_u16: Vec<u16> = values.iter().map(|&v| u16::from(v)).collect();
        let mut bytes = Vec::new();
        SimdBp::<STRIDE>::encode(&as_u16, &mut bytes);
        let mut starts_bytes = Vec::new();
        SimdBp::<STRIDE>::locate_groups(&bytes, values.len(), &mut starts_bytes);
        let words = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&p| u16::from_le_bytes(p))
            .collect();
        SimdBpRow {
            n: values.len(),
            stored: bytes.len(),
            header_bytes: SimdBp::<STRIDE>::headers_len(values.len()),
            words,
            // Every start is even (headers and group data are whole u16 words).
            starts: starts_bytes.iter().map(|&b| (b / 2) as u32).collect(),
            kernel: Kernel::best(STRIDE),
        }
    }

    fn len(&self, row: &SimdBpRow) -> usize {
        row.n
    }

    fn parts(&self, row: &SimdBpRow) -> Parts {
        Parts {
            meta: row.header_bytes,
            dense: row.stored - row.header_bytes,
            sparse: 0,
        }
    }

    fn decode_window(&self, row: &SimdBpRow, window: usize, out: &mut [u16; WINDOW]) {
        let first = window * WINDOW;
        let g = first / Self::GL;
        if row.starts[g] == row.starts[g + 1] {
            // Width 0: an all-zero group, nothing to unpack (same shortcut as the hybrid).
            out.fill(0);
            return;
        }
        let mut buf = [0u16; BUF];
        Self::unpack(row, g, &mut buf);
        let at = first % Self::GL;
        out.copy_from_slice(&buf[at..at + WINDOW]);
        // Padding of the last group is zero, so a partial last window is already 0
        // past the end of the row.
    }

    fn decode_all(&self, row: &SimdBpRow, out: &mut [u16]) {
        assert_eq!(out.len(), row.n);
        let mut buf = [0u16; BUF];
        for (g, chunk) in out.chunks_mut(Self::GL).enumerate() {
            let (s, e) = (row.starts[g] as usize, row.starts[g + 1] as usize);
            let width = (e - s) / STRIDE;
            if width == 0 {
                chunk.fill(0);
            } else if chunk.len() == Self::GL {
                row.kernel.unpack(STRIDE, width, &row.words[s..e], chunk);
            } else {
                row.kernel
                    .unpack(STRIDE, width, &row.words[s..e], &mut buf[..Self::GL]);
                chunk.copy_from_slice(&buf[..chunk.len()]);
            }
        }
    }
    /// Unpacks the 256/GL SIMDBP groups under `g` straight into `out` (the padding of the
    /// last group is zero; groups past the end of the row are zero-filled).
    fn decode_group(&self, row: &SimdBpRow, g: usize, out: &mut [u16; GROUP]) {
        let per = GROUP / Self::GL;
        let n_groups = row.starts.len() - 1;
        for (i, chunk) in out.chunks_mut(Self::GL).enumerate() {
            let sg = g * per + i;
            if sg >= n_groups {
                chunk.fill(0);
                continue;
            }
            let (s, e) = (row.starts[sg] as usize, row.starts[sg + 1] as usize);
            let width = (e - s) / STRIDE;
            if width == 0 {
                chunk.fill(0);
            } else {
                row.kernel.unpack(STRIDE, width, &row.words[s..e], chunk);
            }
        }
    }

    /// Like Parker's `Decompressor::prefetch`: the first line of the group's data.
    #[inline]
    fn prefetch_group(&self, row: &SimdBpRow, g: usize) {
        let sg = g * (GROUP / Self::GL);
        if let Some(&s) = row.starts.get(sg) {
            prefetch_ptr(row.words.as_ptr().wrapping_add(s as usize));
        }
    }

    const HAS_PREFETCH: bool = true;
}

/// SimdBp256 read with the single-window extract (H2): same stored bytes and row as
/// [`LabSimdBp256`], but a window is decoded from one packed register of its group
/// (`lab::window`) instead of unpacking the whole group.
#[derive(Clone, Copy, Debug, Default)]
pub struct LabSimdBp256Window;

impl LabCodec for LabSimdBp256Window {
    type Row = (SimdBpRow, crate::lab::window::Extract);

    fn name(&self) -> String {
        "SimdBp256+Window".into()
    }

    fn encode(&self, values: &[u8]) -> Self::Row {
        (
            LabSimdBp256::default().encode(values),
            crate::lab::window::Extract::best(),
        )
    }

    fn len(&self, row: &Self::Row) -> usize {
        row.0.n
    }

    fn parts(&self, row: &Self::Row) -> Parts {
        LabSimdBp256::default().parts(&row.0)
    }

    #[inline]
    fn decode_window(&self, row: &Self::Row, window: usize, out: &mut [u16; WINDOW]) {
        let (r, ex) = row;
        let g = window / 16; // 16 windows per 256-value group
        let (s, e) = (r.starts[g] as usize, r.starts[g + 1] as usize);
        // e - s = 16 × width; width 0 → zeros (handled by `run`).
        ex.run(&r.words[s..e], (e - s) / 16, window % 16, out);
    }

    fn decode_all(&self, row: &Self::Row, out: &mut [u16]) {
        LabSimdBp256::default().decode_all(&row.0, out)
    }
    fn decode_group(&self, row: &Self::Row, g: usize, out: &mut [u16; GROUP]) {
        LabSimdBp256::default().decode_group(&row.0, g, out)
    }

    #[inline]
    fn prefetch_group(&self, row: &Self::Row, g: usize) {
        LabSimdBp256::default().prefetch_group(&row.0, g)
    }

    const HAS_PREFETCH: bool = true;
}
