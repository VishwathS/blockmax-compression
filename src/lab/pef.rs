//! Partitioned Elias-Fano positions + 1-byte values (H3).
//!
//! Format follows Ottaviano & Venturini, "Partitioned Elias-Fano indexes", SIGIR 2014:
//! the sorted positions are cut into partitions; each partition is coded relative to
//! its own base (previous partition's last position + 1) with whichever of three
//! encodings is smallest:
//! - **all-ones**: the partition covers every position of its range (0 bits);
//! - **bitvector**: one bit per position of its range;
//! - **Elias-Fano**: `l = floor(log2(u / n))` low bits per element + unary high bits.
//!
//! Partitioning: exact dynamic program over cut points every [`GRAIN`] elements, with
//! partitions of at most [`MAX_PART`] elements, minimising stored bits (each partition
//! also pays its [`META_BYTES`] of top-level metadata). O&V use a (1+ε)-approximate DP
//! over all cut points; the grain is our simplification (noted in the H3 checkpoint).
//!
//! Values (the 8-bit block maxes) are stored as plain bytes in position order, as in
//! `EliasFanoPosVal`, so the two differ only in how positions are coded.
//!
//! Window lookup is written for 16-wide windows (no general rank + iterator):
//! a fixed-step binary search over partition upper bounds, then, inside a partition,
//! - all-ones: the window's ranks are `x0 - base ..` directly;
//! - bitvector: one ≤16-bit read for the window, rank from a u16 sample every 256 bits
//!   plus ≤ 5 popcounts;
//! - Elias-Fano: `select0` of the window's first bucket (u16 sample every 64 zeros plus
//!   one or two 56-bit reads), then walk the high bits only until the window ends.
//!
//! ```text
//! top level, per partition: upper u32 | rank u32 | bit offset u32 | kind u8
//!     kind 0 = all-ones, 1 = bitvector, 2 + l = Elias-Fano with l low bits
//! bit stream, per partition:
//!     bitvector:   [u16 rank sample per 256 bits, from the 2nd block][u bits]
//!     Elias-Fano:  [u16 select0 sample per 64 zeros, from the 64th][n × l low bits]
//!                  [high bits: n ones + ((u-1) >> l) + 1 zeros]
//! ```

use crate::lab::posting::{BitWriter, get_bits, postings, select_in_word, upper_bound};
use crate::lab::{GROUP, LabCodec, Parts, WINDOW};

/// Cut points every GRAIN elements.
pub const GRAIN: usize = 32;
/// Largest partition, in elements.
pub const MAX_PART: usize = 1024;
/// Top-level bytes per partition (upper, rank, offset, kind).
pub const META_BYTES: usize = 13;
const BV_SAMPLE: usize = 256;
const Z_SAMPLE: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Ones,
    Bitvector,
    Ef(u32),
}

fn ef_l(n: usize, u: usize) -> u32 {
    if u > n { (u / n).ilog2() } else { 0 }
}

/// Cheapest encoding of a partition with `n` elements over universe `u`, and its bits.
fn choose(n: usize, u: usize) -> (Kind, usize) {
    if n == u {
        return (Kind::Ones, 0);
    }
    let bv = u + 16 * ((u - 1) / BV_SAMPLE);
    let l = ef_l(n, u);
    let zeros = ((u - 1) >> l) + 1;
    let ef = n * l as usize + n + zeros + 16 * ((zeros - 1) / Z_SAMPLE);
    if bv <= ef {
        (Kind::Bitvector, bv)
    } else {
        (Kind::Ef(l), ef)
    }
}

pub struct PefRow {
    n: usize,
    upper: Vec<u32>,
    rank: Vec<u32>, // len P + 1
    off: Vec<u32>,
    kind: Vec<u8>,
    bits: Vec<u64>,
    stored_bits: usize,
    values: Vec<u8>,
}

impl PefRow {
    /// M2 (hp-lab cold rows): drops spare Vec capacity.
    pub fn shrink_to_fit(&mut self) {
        self.upper.shrink_to_fit();
        self.rank.shrink_to_fit();
        self.off.shrink_to_fit();
        self.kind.shrink_to_fit();
        self.bits.shrink_to_fit();
        self.values.shrink_to_fit();
    }

    /// M2: heap bytes held by the row (Vec capacities), i.e. what it costs resident.
    pub fn heap_bytes(&self) -> usize {
        4 * (self.upper.capacity() + self.rank.capacity() + self.off.capacity())
            + self.kind.capacity()
            + 8 * self.bits.capacity()
            + self.values.capacity()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PartitionedEf;

impl PartitionedEf {
    /// Compact position bytes for sorted, unique positions, including row metadata.
    pub fn position_bytes(pos: &[u32]) -> usize {
        if pos.is_empty() {
            return 4;
        }
        let cuts = Self::partition(pos);
        let bits: usize = cuts
            .windows(2)
            .map(|cut| {
                let (a, b) = (cut[0], cut[1]);
                let base = if a == 0 { 0 } else { pos[a - 1] as usize + 1 };
                choose(b - a, pos[b - 1] as usize - base + 1).1
            })
            .sum();
        4 + META_BYTES * (cuts.len() - 1) + bits.div_ceil(8)
    }

    /// Optimal cut points (element indices, starting with 0 and ending with m).
    fn partition(pos: &[u32]) -> Vec<usize> {
        let m = pos.len();
        let mut nodes: Vec<usize> = (0..m).step_by(GRAIN).collect();
        nodes.push(m);
        let mut best = vec![usize::MAX; nodes.len()];
        let mut from = vec![0usize; nodes.len()];
        best[0] = 0;
        let span = MAX_PART / GRAIN;
        for j in 1..nodes.len() {
            for i in j.saturating_sub(span)..j {
                let (a, b) = (nodes[i], nodes[j]);
                let base = if a == 0 { 0 } else { pos[a - 1] as usize + 1 };
                let u = pos[b - 1] as usize - base + 1;
                let c = best[i] + choose(b - a, u).1 + 8 * META_BYTES;
                if c < best[j] {
                    best[j] = c;
                    from[j] = i;
                }
            }
        }
        let mut cuts = vec![m];
        let mut j = nodes.len() - 1;
        while j > 0 {
            j = from[j];
            cuts.push(nodes[j]);
        }
        cuts.reverse();
        cuts
    }

    #[inline]
    fn base(row: &PefRow, k: usize) -> usize {
        if k == 0 {
            0
        } else {
            row.upper[k - 1] as usize + 1
        }
    }

    /// Position in the high bits of zero number `r` (0-based) of an EF partition.
    #[inline]
    fn select0(bits: &[u64], zs: usize, hi: usize, r: usize) -> usize {
        let k = r / Z_SAMPLE;
        let mut q = if k == 0 {
            hi
        } else {
            hi + get_bits(bits, zs + 16 * (k - 1), 16) as usize
        };
        let mut j = (r % Z_SAMPLE) as u32;
        loop {
            let z = !get_bits(bits, q, 56) & ((1u64 << 56) - 1);
            let c = z.count_ones();
            if j < c {
                return q + select_in_word(z, j) as usize - hi;
            }
            j -= c;
            q += 56;
        }
    }

    /// Calls `emit(x, value_index)` for every element of partition `k` with local
    /// position in `[x0, x1)`.
    #[inline]
    fn scan<F: FnMut(usize, usize)>(row: &PefRow, k: usize, x0: usize, x1: usize, mut emit: F) {
        let r0 = row.rank[k] as usize;
        let n = row.rank[k + 1] as usize - r0;
        let off = row.off[k] as usize;
        let u = row.upper[k] as usize - Self::base(row, k) + 1;
        match row.kind[k] {
            0 => {
                for x in x0..x1 {
                    emit(x, r0 + x);
                }
            }
            1 => {
                let ns = (u - 1) / BV_SAMPLE;
                let bv = off + 16 * ns;
                let blk = x0 / BV_SAMPLE;
                let mut rank = if blk == 0 {
                    0
                } else {
                    get_bits(&row.bits, off + 16 * (blk - 1), 16) as usize
                };
                let mut q = blk * BV_SAMPLE;
                while q + 56 <= x0 {
                    rank += get_bits(&row.bits, bv + q, 56).count_ones() as usize;
                    q += 56;
                }
                rank += get_bits(&row.bits, bv + q, x0 - q).count_ones() as usize;
                // One read for a window (x1 - x0 <= 16); 56-bit steps for a full decode.
                let mut s = x0;
                while s < x1 {
                    let width = (x1 - s).min(56);
                    let mut w = get_bits(&row.bits, bv + s, width);
                    while w != 0 {
                        let t = w.trailing_zeros() as usize;
                        emit(s + t, r0 + rank);
                        rank += 1;
                        w &= w - 1;
                    }
                    s += width;
                }
            }
            kd => {
                let l = usize::from(kd - 2);
                let zeros = ((u - 1) >> l) + 1;
                let zs = off;
                let lows = zs + 16 * ((zeros - 1) / Z_SAMPLE);
                let hi = lows + n * l;
                let (h0, h1) = (x0 >> l, (x1 - 1) >> l);
                let (mut q, mut idx) = if h0 == 0 {
                    (0, 0)
                } else {
                    let z = Self::select0(&row.bits, zs, hi, h0 - 1);
                    (z + 1, z + 1 - h0)
                };
                let mut bucket = h0;
                loop {
                    let mut w = get_bits(&row.bits, hi + q, 56);
                    let mut used = 0;
                    while w != 0 {
                        let t = w.trailing_zeros() as usize;
                        bucket += t;
                        if bucket > h1 {
                            return;
                        }
                        let x = (bucket << l) | get_bits(&row.bits, lows + idx * l, l) as usize;
                        if x >= x1 {
                            return;
                        }
                        if x >= x0 {
                            emit(x, r0 + idx);
                        }
                        idx += 1;
                        if idx == n {
                            return;
                        }
                        w >>= t + 1;
                        used += t + 1;
                    }
                    bucket += 56 - used;
                    if bucket > h1 {
                        return;
                    }
                    q += 56;
                }
            }
        }
    }
}

impl PartitionedEf {
    /// Encodes sorted, unique, in-range positions with one value per position.
    pub fn encode_postings(n: usize, pos: &[u32], vals: Vec<u8>) -> PefRow {
        assert_eq!(pos.len(), vals.len());
        assert!(pos.windows(2).all(|p| p[0] < p[1]));
        assert!(pos.last().is_none_or(|&p| (p as usize) < n));
        let mut row = PefRow {
            n,
            upper: Vec::new(),
            rank: vec![0],
            off: Vec::new(),
            kind: Vec::new(),
            bits: Vec::new(),
            stored_bits: 0,
            values: vals,
        };
        let mut w = BitWriter::default();
        if !pos.is_empty() {
            let cuts = Self::partition(pos);
            for c in cuts.windows(2) {
                let (a, b) = (c[0], c[1]);
                let base = if a == 0 { 0 } else { pos[a - 1] as usize + 1 };
                let xs: Vec<usize> = pos[a..b].iter().map(|&p| p as usize - base).collect();
                let (n, u) = (b - a, xs[b - a - 1] + 1);
                let (kind, cost) = choose(n, u);
                row.upper.push(pos[b - 1]);
                row.rank.push(b as u32);
                row.off.push(u32::try_from(w.len).expect("row bits < 2^32"));
                let start = w.len;
                match kind {
                    Kind::Ones => row.kind.push(0),
                    Kind::Bitvector => {
                        row.kind.push(1);
                        // Rank samples: ones before bit 256 s, s = 1..
                        let ns = (u - 1) / BV_SAMPLE;
                        for s in 1..=ns {
                            let r = xs.partition_point(|&x| x < s * BV_SAMPLE);
                            w.push(r as u64, 16);
                        }
                        let bv = w.len;
                        for &x in &xs {
                            w.set(bv + x);
                        }
                        w.pad_to(bv + u);
                    }
                    Kind::Ef(l) => {
                        let l = l as usize;
                        row.kind.push(2 + l as u8);
                        let zeros = ((u - 1) >> l) + 1;
                        // Positions in the high bits of every zero: zero h ends bucket h,
                        // at (number of elements with high <= h) + h.
                        let zero_pos = |h: usize| xs.partition_point(|&x| (x >> l) <= h) + h;
                        for s in 1..=(zeros - 1) / Z_SAMPLE {
                            w.push(zero_pos(s * Z_SAMPLE) as u64, 16);
                        }
                        for &x in &xs {
                            w.push((x & ((1 << l) - 1)) as u64, l);
                        }
                        let hi = w.len;
                        for (i, &x) in xs.iter().enumerate() {
                            w.set(hi + (x >> l) + i);
                        }
                        w.pad_to(hi + n + zeros);
                    }
                }
                debug_assert_eq!(w.len - start, cost, "cost model");
            }
        }
        row.stored_bits = w.len;
        w.words.extend_from_slice(&[0, 0]); // read padding
        row.bits = w.words;
        row
    }

    /// Serializes a row to bytes (BS1 benchmark reference format). Layout, little endian:
    /// `u32 partitions, u32 values, u32 stored_bits`, then `upper[P] u32`, `rank[1..=P] u32`
    /// (rank[0] is always 0), `off[P] u32`, `kind[P] u8`, the bit stream rounded up to
    /// whole bytes, and one byte per value. `n` is not stored (the caller knows it).
    pub fn to_bytes(row: &PefRow, out: &mut Vec<u8>) {
        Self::positions_to_bytes(row, out);
        out.extend_from_slice(&row.values);
    }

    /// Writes the exact PEF prefix, including the posting count but omitting values.
    pub(crate) fn positions_to_bytes(row: &PefRow, out: &mut Vec<u8>) {
        let p = row.upper.len();
        for x in [p, row.values.len(), row.stored_bits] {
            out.extend_from_slice(&u32::try_from(x).expect("fits u32").to_le_bytes());
        }
        for list in [&row.upper[..], &row.rank[1..], &row.off[..]] {
            for x in list {
                out.extend_from_slice(&x.to_le_bytes());
            }
        }
        out.extend_from_slice(&row.kind);
        let bit_bytes = row.stored_bits.div_ceil(8);
        out.extend(
            row.bits
                .iter()
                .flat_map(|w| w.to_le_bytes())
                .take(bit_bytes),
        );
    }

    /// Inverse of [`Self::to_bytes`]. Returns the row and the number of bytes consumed.
    pub fn from_bytes(n: usize, bytes: &[u8]) -> (PefRow, usize) {
        let (mut row, at, nv) = Self::read_prefix(n, bytes);
        row.values = bytes[at..at + nv].to_vec();
        (row, at + nv)
    }

    /// Decodes a positions-only prefix and returns the remaining value streams.
    pub(crate) fn positions_from_bytes(n: usize, bytes: &[u8]) -> (Vec<u32>, &[u8]) {
        let (row, at, nv) = Self::read_prefix(n, bytes);
        let mut positions = Vec::with_capacity(nv);
        Self::visit_positions(&row, |p, _| positions.push(p));
        assert_eq!(positions.len(), nv);
        (positions, &bytes[at..])
    }

    fn read_prefix(n: usize, bytes: &[u8]) -> (PefRow, usize, usize) {
        let mut at = 0;
        let u32_at = |at: &mut usize| {
            let v = u32::from_le_bytes(bytes[*at..*at + 4].try_into().unwrap());
            *at += 4;
            v
        };
        let p = u32_at(&mut at) as usize;
        let nv = u32_at(&mut at) as usize;
        let stored_bits = u32_at(&mut at) as usize;
        let upper: Vec<u32> = (0..p).map(|_| u32_at(&mut at)).collect();
        let mut rank = vec![0];
        rank.extend((0..p).map(|_| u32_at(&mut at)));
        let off: Vec<u32> = (0..p).map(|_| u32_at(&mut at)).collect();
        let kind = bytes[at..at + p].to_vec();
        at += p;
        let bit_bytes = stored_bits.div_ceil(8);
        let mut bits = vec![0u64; bit_bytes.div_ceil(8) + 2]; // + read padding
        for (i, &b) in bytes[at..at + bit_bytes].iter().enumerate() {
            bits[i / 8] |= u64::from(b) << (8 * (i % 8));
        }
        at += bit_bytes;

        let row = PefRow {
            n,
            upper,
            rank,
            off,
            kind,
            bits,
            stored_bits,
            values: Vec::new(),
        };
        (row, at, nv)
    }

    /// Visits the stored positions and values without allocating a dense row.
    pub fn visit_postings(row: &PefRow, mut emit: impl FnMut(u32, u8)) {
        Self::visit_positions(row, |p, i| emit(p, row.values[i]));
    }

    fn visit_positions(row: &PefRow, mut emit: impl FnMut(u32, usize)) {
        for k in 0..row.upper.len() {
            let base = Self::base(row, k);
            let len = row.upper[k] as usize - base + 1;
            Self::scan(row, k, 0, len, |x, i| emit((base + x) as u32, i));
        }
    }
}

impl LabCodec for PartitionedEf {
    type Row = PefRow;

    fn name(&self) -> String {
        "PartitionedEF".into()
    }

    fn encode(&self, values: &[u8]) -> PefRow {
        let (pos, vals) = postings(values);
        Self::encode_postings(values.len(), &pos, vals)
    }

    fn len(&self, row: &PefRow) -> usize {
        row.n
    }

    fn parts(&self, row: &PefRow) -> Parts {
        Parts {
            meta: 4 + META_BYTES * row.upper.len(),
            dense: 0,
            sparse: row.stored_bits.div_ceil(8) + row.values.len(),
        }
    }

    #[inline]
    fn decode_window(&self, row: &PefRow, window: usize, out: &mut [u16; WINDOW]) {
        Self::decode_range(row, window * WINDOW, out);
    }

    /// One group: the same partition scan as a window, over 256 positions.
    fn decode_group(&self, row: &PefRow, g: usize, out: &mut [u16; GROUP]) {
        Self::decode_range(row, g * GROUP, out);
    }

    fn decode_all(&self, row: &PefRow, out: &mut [u16]) {
        Self::decode_all_impl(row, out)
    }
}

impl PartitionedEf {
    /// Decodes positions [a, a + out.len()) (past the end: 0).
    #[inline]
    fn decode_range(row: &PefRow, a: usize, out: &mut [u16]) {
        out.fill(0);
        let b = a + out.len();
        // First partition whose upper bound is >= a.
        let mut k = if a == 0 {
            0
        } else {
            upper_bound(&row.upper, a as u32 - 1)
        };
        while k < row.upper.len() {
            let base = Self::base(row, k);
            if base >= b {
                return;
            }
            let x0 = a.saturating_sub(base);
            let x1 = (b - base).min(row.upper[k] as usize - base + 1);
            Self::scan(row, k, x0, x1, |x, vi| {
                out[base + x - a] = u16::from(row.values[vi]);
            });
            k += 1;
        }
    }

    fn decode_all_impl(row: &PefRow, out: &mut [u16]) {
        assert_eq!(out.len(), row.n);
        out.fill(0);
        for k in 0..row.upper.len() {
            let base = Self::base(row, k);
            let u = row.upper[k] as usize - base + 1;
            Self::scan(row, k, 0, u, |x, vi| {
                out[base + x] = u16::from(row.values[vi]);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_three_kinds_appear_and_roundtrip() {
        // Dense run (all-ones), half-dense stretch (bitvector), sparse tail (EF).
        let mut v = vec![0u8; 200_000];
        for x in &mut v[1000..3000] {
            *x = 7;
        }
        for i in (5000..15000).step_by(2) {
            v[i] = (i % 255 + 1) as u8;
        }
        for i in (20_000..200_000).step_by(97) {
            v[i] = 3;
        }
        let c = PartitionedEf;
        let row = c.encode(&v);
        for kind in [0u8, 1] {
            assert!(
                row.kind.contains(&kind),
                "kind {kind} missing: {:?}",
                row.kind
            );
        }
        assert!(row.kind.iter().any(|&k| k >= 2));
        let mut out = vec![0u16; v.len()];
        c.decode_all(&row, &mut out);
        assert!(out.iter().zip(&v).all(|(&o, &x)| o == u16::from(x)));
        let mut w = [0u16; WINDOW];
        for win in 0..v.len() / WINDOW {
            c.decode_window(&row, win, &mut w);
            for j in 0..WINDOW {
                assert_eq!(
                    w[j],
                    u16::from(v[win * WINDOW + j]),
                    "window {win} slot {j}"
                );
            }
        }
    }

    #[test]
    fn cost_model_matches_choice() {
        assert_eq!(choose(5, 5).0, Kind::Ones);
        assert_eq!(choose(100, 150).0, Kind::Bitvector);
        assert_eq!(choose(10, 100_000).0, Kind::Ef(13));
    }
}
