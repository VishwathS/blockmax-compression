//! H3 shared code: a block-max row viewed as a **posting list**.
//!
//! A row of `n` block maxes becomes the sorted positions of its nonzero entries
//! (the "docids") plus their 8-bit values (the "frequencies"). The H3 codecs
//! (Partitioned Elias-Fano, OptPFD, Simple8b, Simple16, VarintG8IU) encode those two
//! streams the way an inverted index would.
//!
//! The chunked codecs (all but PEF) share [`Chunked`]: postings are cut into chunks of
//! [`CHUNK`] = 128, and a skip table keeps each chunk's first position (u32) and byte
//! offset (u32), so a random window costs one binary search over chunk starts plus
//! the decode of one (rarely two) chunks. Inside a chunk the first position comes from
//! the skip table, the other positions are stored as d-gaps; codecs store `gap - 1`
//! and `value - 1` (both are >= 1), so the smallest gap/value costs zero bits.

use crate::lab::{GROUP, LabCodec, Parts, WINDOW};

/// Postings per chunk (skip-table granularity) for the chunked codecs.
pub const CHUNK: usize = 128;

/// Positions and values of the nonzero entries of a row.
pub fn postings(values: &[u8]) -> (Vec<u32>, Vec<u8>) {
    let mut pos = Vec::new();
    let mut val = Vec::new();
    for (i, &v) in values.iter().enumerate() {
        if v != 0 {
            pos.push(i as u32);
            val.push(v);
        }
    }
    (pos, val)
}

// ---------------------------------------------------------------------------------
// Bits
// ---------------------------------------------------------------------------------

/// Appends little-endian bit fields to a `u64` vector (bit 0 of word 0 first).
#[derive(Default, Debug, Clone)]
pub struct BitWriter {
    pub words: Vec<u64>,
    /// Number of bits written.
    pub len: usize,
}

impl BitWriter {
    /// Appends the low `width` bits of `v` (`width <= 64`).
    pub fn push(&mut self, v: u64, width: usize) {
        if width == 0 {
            return;
        }
        let v = if width == 64 {
            v
        } else {
            v & ((1u64 << width) - 1)
        };
        let (idx, sh) = (self.len / 64, self.len % 64);
        if idx == self.words.len() {
            self.words.push(0);
        }
        self.words[idx] |= v << sh;
        if sh + width > 64 {
            self.words.push(v >> (64 - sh));
        }
        self.len += width;
    }

    /// Sets bit `i` (must be < len after the fact; grows the vector).
    pub fn set(&mut self, i: usize) {
        while self.words.len() <= i / 64 {
            self.words.push(0);
        }
        self.words[i / 64] |= 1 << (i % 64);
        self.len = self.len.max(i + 1);
    }

    /// Pads with zero bits up to `len` bits.
    pub fn pad_to(&mut self, len: usize) {
        assert!(len >= self.len);
        self.len = len;
        while self.words.len() * 64 < len {
            self.words.push(0);
        }
    }
}

/// Reads `width` (0..=57) bits at bit `pos`. `words` must have a word past the
/// last one touched (callers keep one zero word of padding).
#[inline]
pub fn get_bits(words: &[u64], pos: usize, width: usize) -> u64 {
    let (idx, sh) = (pos >> 6, pos & 63);
    // Two-word read; `<< (64 - sh)` is done as `<< 1 << (63 - sh)` so sh = 0 is fine.
    let lo = words[idx] >> sh;
    let hi = (words[idx + 1] << 1) << (63 - sh);
    (lo | hi) & ((1u64 << width) - 1)
}

/// Index of the `k`-th (0-based) set bit of `w` (requires `k < popcount(w)`).
#[inline]
pub fn select_in_word(mut w: u64, mut k: u32) -> u32 {
    // Byte by byte, then bit by bit inside the byte (at most 8 + 8 steps).
    let mut base = 0;
    loop {
        let c = (w & 0xFF).count_ones();
        if k < c {
            break;
        }
        k -= c;
        w >>= 8;
        base += 8;
    }
    let mut b = w & 0xFF;
    for _ in 0..k {
        b &= b - 1; // clear lowest set bit
    }
    base + b.trailing_zeros()
}

/// `xs.partition_point(|&x| x <= a)` with a fixed number of steps (no data-dependent
/// branches), as in `hybrid::lower_bound_pos`.
#[inline]
pub fn upper_bound(xs: &[u32], a: u32) -> usize {
    let mut n = xs.len();
    if n == 0 {
        return 0;
    }
    let mut base = 0usize;
    while n > 1 {
        let half = n / 2;
        base = if xs[base + half] <= a {
            base + half
        } else {
            base
        };
        n -= half;
    }
    base + usize::from(xs[base] <= a)
}

// ---------------------------------------------------------------------------------
// Chunked posting codecs
// ---------------------------------------------------------------------------------

/// How one chunk of postings is stored. `positions[0]` is the chunk's first position
/// (kept in the skip table by [`Chunked`], so codecs need not store it).
pub trait ChunkCodec: Copy {
    fn name(&self) -> String;
    /// Appends the chunk to `out`. `positions` and `vals` have the same length
    /// (1..=CHUNK); positions strictly increase; vals are >= 1.
    fn encode_chunk(&self, positions: &[u32], vals: &[u8], out: &mut Vec<u8>);
    /// Decodes a chunk of `n` postings from `data` (which may run past the chunk:
    /// the row keeps [`TAIL_PAD`] bytes of padding). `first` = its first position.
    fn decode_chunk(
        &self,
        data: &[u8],
        n: usize,
        first: u32,
        positions: &mut [u32; CHUNK],
        vals: &mut [u8; CHUNK],
    );
}

/// Zero bytes kept after a row's payload so decoders may over-read (SIMD loads).
pub const TAIL_PAD: usize = 32;

/// A row stored by a [`ChunkCodec`].
pub struct ChunkedRow {
    n: usize,
    m: usize,
    first: Vec<u32>,
    offset: Vec<u32>,
    payload: Vec<u8>,
}

/// Wraps a [`ChunkCodec`] into a lab codec with a chunk skip table.
#[derive(Clone, Copy, Debug)]
pub struct Chunked<C>(pub C);

impl<C: ChunkCodec> Chunked<C> {
    #[inline]
    fn chunk_len(row: &ChunkedRow, c: usize) -> usize {
        (row.m - c * CHUNK).min(CHUNK)
    }

    #[inline]
    fn decode(&self, row: &ChunkedRow, c: usize, pos: &mut [u32; CHUNK], val: &mut [u8; CHUNK]) {
        let off = row.offset[c] as usize;
        self.0.decode_chunk(
            &row.payload[off..],
            Self::chunk_len(row, c),
            row.first[c],
            pos,
            val,
        );
    }
}

impl<C: ChunkCodec> LabCodec for Chunked<C> {
    type Row = ChunkedRow;

    fn name(&self) -> String {
        self.0.name()
    }

    fn encode(&self, values: &[u8]) -> ChunkedRow {
        let (pos, val) = postings(values);
        let mut row = ChunkedRow {
            n: values.len(),
            m: pos.len(),
            first: Vec::new(),
            offset: Vec::new(),
            payload: Vec::new(),
        };
        for (p, v) in pos.chunks(CHUNK).zip(val.chunks(CHUNK)) {
            row.first.push(p[0]);
            row.offset
                .push(u32::try_from(row.payload.len()).expect("payload < 4 GiB"));
            self.0.encode_chunk(p, v, &mut row.payload);
        }
        row.payload.extend_from_slice(&[0u8; TAIL_PAD]);
        row
    }

    fn len(&self, row: &ChunkedRow) -> usize {
        row.n
    }

    fn parts(&self, row: &ChunkedRow) -> Parts {
        Parts {
            // posting count (u32) + skip table (first position u32, offset u32 per chunk)
            meta: 4 + 8 * row.first.len(),
            dense: 0,
            sparse: row.payload.len() - TAIL_PAD,
        }
    }

    #[inline]
    fn decode_window(&self, row: &ChunkedRow, window: usize, out: &mut [u16; WINDOW]) {
        out.fill(0);
        let a = (window * WINDOW) as u32;
        let b = a + WINDOW as u32;
        // Last chunk whose first position is <= a (or chunk 0).
        let mut c = upper_bound(&row.first, a).saturating_sub(1);
        if row.first.is_empty() {
            return;
        }
        let mut pos = [0u32; CHUNK];
        let mut val = [0u8; CHUNK];
        loop {
            if row.first[c] >= b {
                return;
            }
            self.decode(row, c, &mut pos, &mut val);
            let n = Self::chunk_len(row, c);
            let mut i = pos[..n].partition_point(|&p| p < a);
            while i < n && pos[i] < b {
                out[(pos[i] - a) as usize] = u16::from(val[i]);
                i += 1;
            }
            // A window spans 16 positions, so it reaches at most one more chunk.
            if i < n || c + 1 >= row.first.len() {
                return;
            }
            c += 1;
        }
    }

    fn decode_all(&self, row: &ChunkedRow, out: &mut [u16]) {
        assert_eq!(out.len(), row.n);
        out.fill(0);
        let mut pos = [0u32; CHUNK];
        let mut val = [0u8; CHUNK];
        for c in 0..row.first.len() {
            self.decode(row, c, &mut pos, &mut val);
            let n = Self::chunk_len(row, c);
            for i in 0..n {
                out[pos[i] as usize] = u16::from(val[i]);
            }
        }
    }
    /// One group = positions [256 g, 256 g + 256): decodes each overlapping chunk once.
    fn decode_group(&self, row: &ChunkedRow, g: usize, out: &mut [u16; GROUP]) {
        out.fill(0);
        if row.first.is_empty() {
            return;
        }
        let a = (g * GROUP) as u32;
        let b = a + GROUP as u32;
        let mut c = upper_bound(&row.first, a).saturating_sub(1);
        let mut pos = [0u32; CHUNK];
        let mut val = [0u8; CHUNK];
        while c < row.first.len() && row.first[c] < b {
            self.decode(row, c, &mut pos, &mut val);
            let n = Self::chunk_len(row, c);
            let mut i = pos[..n].partition_point(|&p| p < a);
            while i < n && pos[i] < b {
                out[(pos[i] - a) as usize] = u16::from(val[i]);
                i += 1;
            }
            if i < n {
                return;
            }
            c += 1;
        }
    }
}

/// `gap - 1` for postings 1.. of a chunk (posting 0's position is in the skip table).
pub fn gaps_minus_one(positions: &[u32]) -> Vec<u32> {
    positions.windows(2).map(|w| w[1] - w[0] - 1).collect()
}

/// Turns decoded `gap - 1` values (in `pos[1..n]`) into positions, in place.
#[inline]
pub fn prefix_positions(first: u32, pos: &mut [u32; CHUNK], n: usize) {
    pos[0] = first;
    for i in 1..n {
        pos[i] = pos[i - 1] + pos[i] + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bits_roundtrip() {
        let mut w = BitWriter::default();
        let fields: Vec<(u64, usize)> = (0..500)
            .map(|i| ((i as u64 * 2654435761) & ((1 << (i % 58)) - 1), i % 58))
            .collect();
        for &(v, wd) in &fields {
            w.push(v, wd);
        }
        w.words.push(0);
        let mut at = 0;
        for &(v, wd) in &fields {
            assert_eq!(get_bits(&w.words, at, wd), v);
            at += wd;
        }
    }

    #[test]
    fn select_and_upper_bound() {
        for w in [1u64, 0x8000_0000_0000_0000, 0xF0F0_1234_0000_FFFF, u64::MAX] {
            let ones: Vec<u32> = (0..64).filter(|&i| (w >> i) & 1 == 1).collect();
            for (k, &i) in ones.iter().enumerate() {
                assert_eq!(select_in_word(w, k as u32), i);
            }
        }
        let xs = [3u32, 5, 5, 9, 100];
        for a in 0..120 {
            assert_eq!(upper_bound(&xs, a), xs.partition_point(|&x| x <= a));
        }
        assert_eq!(upper_bound(&[], 4), 0);
    }
}
