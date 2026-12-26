//! Alternating dense and sparse stretches, with no bit-packing, at both levels.
//!
//! In the style of the method-family-6 one-line description (not a reproduction of any paper).
//! All integers are little-endian. A "slot" is a position inside a region of 65,536 ids
//! (document ids at the block level, superblock numbers at the superblock level).
//!
//! ```text
//! row (empty list: 0 bytes)
//!   u16 number of nonempty regions
//!   per region, 10 bytes: u16 region number, u32 body offset from row start,
//!                         u16 P (dense stretches), u16 T (sparse postings after the last one)
//!   per region, the body:
//!     P headers of 6 bytes: u16 sparse postings since the previous stretch,
//!                           u16 first slot, u16 length - 1
//!     all sparse slots (u16), then all sparse values (u8)
//!     all dense bytes, stretch after stretch (0 = absent slot)
//! ```
use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};

pub struct AltDenseSparse;

impl Bs1Format for AltDenseSparse {
    fn name(&self) -> &'static str {
        "alt_dense_sparse"
    }
    fn describe(&self) -> &'static str {
        "A table of 65,536-slot regions, each alternating one-byte-per-slot dense stretches with uncompressed 2-byte-slot, 1-byte-value sparse postings, split at minimum size."
    }
    fn encode(&self, _: u32, sb: u32, postings: &[Posting]) -> Encoded {
        Encoded {
            blocks: encode_row(postings),
            superblocks: encode_row(&superblock_maxima(postings, sb)),
        }
    }
    fn decode_blocks(&self, _: u32, _: u32, enc: &Encoded) -> Vec<Posting> {
        decode_row(&enc.blocks)
    }
    fn decode_superblocks(&self, _: u32, _: u32, enc: &Encoded) -> Vec<Posting> {
        decode_row(&enc.superblocks)
    }
}

/// Bytes of one region table entry.
pub(crate) const ENTRY: usize = 10;
/// Bytes of one dense stretch header.
pub(super) const HEADER: u64 = 6;
/// Bytes of one sparse posting (u16 slot and u8 value).
pub(super) const SPARSE: u64 = 3;

/// How one posting is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Sparse,
    /// First posting of a new dense stretch.
    Start,
    /// Extends the dense stretch of the previous posting.
    Continue,
}

/// The cheapest split of one region's postings when a sparse posting costs `price` bytes:
/// (total cost at that price, one kind each). It is exact if the price is exact.
///
/// Two states per posting: `s` is the smallest cost so far if this posting is sparse,
/// `d` if it is in a dense stretch. Ties prefer coming from (or continuing) dense.
pub(super) fn split(region: &[Posting], price: u64) -> (u64, Vec<Kind>) {
    // "Impossible" cost, small enough that adding to it cannot overflow.
    const NEVER: u64 = u64::MAX / 2;
    let (mut s, mut d) = (0, NEVER);
    let mut previous = 0;
    // For each posting: was the state before `s` dense, and what did `d` choose?
    let mut choices: Vec<(bool, Kind, bool)> = Vec::with_capacity(region.len());
    for &(id, _) in region {
        // Extending a dense stretch costs one byte per slot, including the empty ones.
        let cont = if d == NEVER {
            NEVER
        } else {
            d + u64::from(id - previous)
        };
        let from_sparse = s + HEADER + 1;
        let from_dense = d + HEADER + 1;
        let (next_d, kind, start_after_dense) = if cont <= from_sparse && cont <= from_dense {
            (cont, Kind::Continue, false)
        } else if from_sparse <= from_dense {
            (from_sparse, Kind::Start, false)
        } else {
            (from_dense, Kind::Start, true)
        };
        let sparse_after_dense = d <= s;
        s = s.min(d) + price;
        d = next_d;
        choices.push((sparse_after_dense, kind, start_after_dense));
        previous = id;
    }
    // Walk back from the cheaper final state.
    let mut dense = d <= s;
    let cost = s.min(d);
    let mut kinds = vec![Kind::Sparse; region.len()];
    for (kind, &(sparse_after_dense, d_kind, start_after_dense)) in
        kinds.iter_mut().zip(&choices).rev()
    {
        if dense {
            *kind = d_kind;
            dense = d_kind == Kind::Continue || start_after_dense;
        } else {
            dense = sparse_after_dense;
        }
    }
    (cost, kinds)
}

/// One region arranged by a split, before it is turned into bytes.
pub(super) struct Arranged {
    /// (sparse postings before it, first slot, last slot) of every dense stretch.
    pub stretches: Vec<(u16, u16, u16)>,
    /// The sparse postings as (slot, value), in slot order.
    pub sparse: Vec<(u16, u8)>,
    /// All dense bytes, stretch after stretch.
    pub dense: Vec<u8>,
    /// Sparse postings after the last stretch.
    pub tail: usize,
}

impl Arranged {
    /// The stretch headers as stored: u16 before, u16 first slot, u16 length - 1.
    pub fn header_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for &(before, first, last) in &self.stretches {
            for field in [before, first, last - first] {
                out.extend_from_slice(&field.to_le_bytes());
            }
        }
        out
    }
}

pub(super) fn arrange(region: &[Posting], kinds: Vec<Kind>) -> Arranged {
    let mut stretches: Vec<(u16, u16, u16)> = Vec::new();
    let mut sparse = Vec::new();
    let mut dense = Vec::new();
    let mut pending = 0usize; // sparse postings since the last stretch
    for (&(id, value), kind) in region.iter().zip(kinds) {
        let slot = id as u16; // the low 16 bits are the slot inside the region
        match kind {
            Kind::Sparse => {
                sparse.push((slot, value));
                pending += 1;
            }
            Kind::Start => {
                stretches.push((u16::try_from(pending).unwrap(), slot, slot));
                pending = 0;
                dense.push(value);
            }
            Kind::Continue => {
                let last = &mut stretches.last_mut().unwrap().2;
                // Zeros for the absent slots between the previous posting and this one.
                dense.resize(dense.len() + usize::from(slot - *last) - 1, 0);
                dense.push(value);
                *last = slot;
            }
        }
    }
    Arranged {
        stretches,
        sparse,
        dense,
        tail: pending,
    }
}

/// One region's body plus its (P, T) counts.
fn encode_region(region: &[Posting]) -> (Vec<u8>, u16, u16) {
    let (cost, kinds) = split(region, SPARSE);
    let a = arrange(region, kinds);
    let mut body = a.header_bytes();
    for &(slot, _) in &a.sparse {
        body.extend_from_slice(&slot.to_le_bytes());
    }
    body.extend(a.sparse.iter().map(|&(_, value)| value));
    body.extend_from_slice(&a.dense);
    debug_assert_eq!(body.len() as u64, cost);
    // A region that is entirely sparse is never full (dense would be cheaper), so T fits.
    (
        body,
        u16::try_from(a.stretches.len()).unwrap(),
        u16::try_from(a.tail).unwrap(),
    )
}

fn encode_row(postings: &[Posting]) -> Vec<u8> {
    encode_table(postings, encode_region)
}

/// Makes one region's body and its (P, T) counts.
pub(super) type EncodeRegion = fn(&[Posting]) -> (Vec<u8>, u16, u16);

/// The region count, the table and the bodies.
pub(super) fn encode_table(postings: &[Posting], encode_region: EncodeRegion) -> Vec<u8> {
    if postings.is_empty() {
        return Vec::new();
    }
    let regions: Vec<&[Posting]> = postings.chunk_by(|a, b| a.0 >> 16 == b.0 >> 16).collect();
    let table_end = 2 + ENTRY * regions.len();
    let mut row = u16::try_from(regions.len()).unwrap().to_le_bytes().to_vec();
    let mut bodies = Vec::new();
    for region in regions {
        let number = (region[0].0 >> 16) as u16;
        let offset = u32::try_from(table_end + bodies.len()).unwrap();
        let (body, p, t) = encode_region(region);
        row.extend_from_slice(&number.to_le_bytes());
        row.extend_from_slice(&offset.to_le_bytes());
        row.extend_from_slice(&p.to_le_bytes());
        row.extend_from_slice(&t.to_le_bytes());
        bodies.extend_from_slice(&body);
    }
    row.extend_from_slice(&bodies);
    row
}

pub(crate) fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn decode_row(row: &[u8]) -> Vec<Posting> {
    let mut out = Vec::new();
    if row.is_empty() {
        return out;
    }
    let count = usize::from(u16_at(row, 0));
    for entry in row[2..2 + ENTRY * count].as_chunks::<ENTRY>().0 {
        let origin = u32::from(u16_at(entry, 0)) << 16;
        let offset = u32::from_le_bytes([entry[2], entry[3], entry[4], entry[5]]) as usize;
        let p = usize::from(u16_at(entry, 6));
        let t = usize::from(u16_at(entry, 8));
        let (headers, rest) = row[offset..].split_at(HEADER as usize * p);
        let headers = headers.as_chunks::<6>().0;
        let sparse = t + headers
            .iter()
            .map(|h| usize::from(u16_at(h, 0)))
            .sum::<usize>();
        let (slots, rest) = rest.split_at(2 * sparse);
        let (values, mut dense) = rest.split_at(sparse);
        // The sparse postings not yet written out, in slot order.
        let mut pairs = slots.as_chunks::<2>().0.iter().zip(values);
        let pair = |(&slot, &value): (&[u8; 2], &u8)| {
            (origin + u32::from(u16::from_le_bytes(slot)), value)
        };
        for h in headers {
            out.extend(pairs.by_ref().take(usize::from(u16_at(h, 0))).map(pair));
            let first = origin + u32::from(u16_at(h, 2));
            let (bytes, after) = dense.split_at(usize::from(u16_at(h, 4)) + 1);
            dense = after;
            for (i, &value) in bytes.iter().enumerate() {
                if value != 0 {
                    out.push((first + i as u32, value));
                }
            }
        }
        out.extend(pairs.map(pair));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Table bytes plus the two-state pass's cost of every region.
    fn expected_len(p: &[Posting]) -> usize {
        if p.is_empty() {
            return 0;
        }
        p.chunk_by(|a, b| a.0 >> 16 == b.0 >> 16)
            .map(|r| ENTRY + split(r, SPARSE).0 as usize)
            .sum::<usize>()
            + 2
    }

    fn check_row(p: &[Posting]) -> Vec<u8> {
        let row = encode_row(p);
        assert_eq!(row.len(), expected_len(p));
        assert_eq!(decode_row(&row), p);
        row
    }

    fn random(len: u32, percent: u32, mut seed: u32) -> Vec<Posting> {
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 16
        };
        let mut p = Vec::new();
        for d in 0..len {
            if next() % 100 < percent {
                p.push((d, (next() % 255 + 1) as u8));
            }
        }
        p
    }

    #[test]
    fn empty_and_single() {
        assert!(check_row(&[]).is_empty());
        // One sparse posting: 2 + 10 table bytes and 3 body bytes.
        assert_eq!(check_row(&[(0, 1)]).len(), 15);
        assert_eq!(check_row(&[(65_535, 255)]).len(), 15);
        assert_eq!(check_row(&[(8_841_822, 9)]).len(), 15);
    }

    #[test]
    fn exact_layout() {
        // One sparse posting, a dense stretch 100..=105 with a hole, one more sparse posting.
        let mut p = vec![(3, 7)];
        p.extend([100, 101, 102, 104, 105].map(|d| (d, d as u8)));
        p.push((900, 8));
        let row = check_row(&p);
        let mut want = vec![1, 0, 0, 0, 12, 0, 0, 0, 1, 0, 1, 0];
        want.extend([1, 0, 100, 0, 5, 0]); // header
        want.extend([3, 0, 132, 3]); // sparse slots 3 and 900
        want.extend([7, 8]); // sparse values
        want.extend([100, 101, 102, 0, 104, 105]); // dense bytes
        assert_eq!(row, want);
    }

    #[test]
    fn full_region() {
        let p: Vec<_> = (0..65_536).map(|d| (d, (d % 255 + 1) as u8)).collect();
        assert_eq!(check_row(&p).len(), 2 + 10 + 6 + 65_536);
    }

    #[test]
    fn stretch_splits_at_region_boundary() {
        let p: Vec<_> = (65_500..65_600).map(|d| (d, 5)).collect();
        let row = check_row(&p);
        assert_eq!(u16_at(&row, 0), 2);
        assert_eq!(row.len(), 2 + 2 * 10 + 2 * 6 + 100);
    }

    #[test]
    fn alternating_dense_and_isolated() {
        let mut p = Vec::new();
        for k in 0..300u32 {
            p.extend((0..40).map(|i| (k * 1000 + i, 1 + (i % 9) as u8)));
            p.push((k * 1000 + 500, 200));
        }
        check_row(&p);
    }

    #[test]
    fn random_densities() {
        for percent in [1, 33, 90] {
            for seed in [1, 2, 3] {
                let p = random(200_000, percent, seed);
                check_row(&p);
                let enc = AltDenseSparse.encode(200_000, 32, &p);
                assert_eq!(AltDenseSparse.decode_blocks(200_000, 32, &enc), p);
                assert_eq!(
                    AltDenseSparse.decode_superblocks(200_000, 32, &enc),
                    superblock_maxima(&p, 32)
                );
            }
        }
    }

    /// Cheapest cost over every possible split, by exhaustive search.
    fn brute(p: &[Posting], i: usize, dense: bool) -> u64 {
        if i == p.len() {
            return 0;
        }
        let mut best = SPARSE + brute(p, i + 1, false);
        best = best.min(HEADER + 1 + brute(p, i + 1, true));
        if dense {
            best = best.min(u64::from(p[i].0 - p[i - 1].0) + brute(p, i + 1, true));
        }
        best
    }

    #[test]
    fn pass_equals_brute_force() {
        for seed in 0..200 {
            let mut p = random(60, 5 + seed % 60, seed);
            p.truncate(12);
            let (cost, kinds) = split(&p, SPARSE);
            assert_eq!(cost, brute(&p, 0, false), "{p:?}");
            // The walked-back choices really cost that much.
            let walked: u64 = kinds
                .iter()
                .enumerate()
                .map(|(i, k)| match k {
                    Kind::Sparse => SPARSE,
                    Kind::Start => HEADER + 1,
                    Kind::Continue => u64::from(p[i].0 - p[i - 1].0),
                })
                .sum();
            assert_eq!(walked, cost);
            check_row(&p);
        }
    }
}
