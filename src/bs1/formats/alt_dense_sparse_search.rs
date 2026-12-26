//! `alt_dense_sparse` with running totals in its headers, so that they can be binary searched.
//!
//! The split, the order of the parts and every field width are those of `alt_dense_sparse`, so
//! the size is the same on purpose. Only three 2-byte fields mean something else: they count
//! from the region's start instead of from the previous stretch.
//!
//! ```text
//! row (empty list: 0 bytes), little-endian
//!   u16 number of nonempty regions (65,536 ids each)
//!   per region, 10 bytes: u16 region number, u32 body offset from row start,
//!                         u16 P (dense stretches), u16 N (all sparse postings)
//!   per region, the body:
//!     P headers of 6 bytes: u16 sparse postings before the stretch, u16 first slot,
//!                           u16 dense bytes before the stretch
//!     N sparse slots (u16), then N sparse values (u8)
//!     all dense bytes, stretch after stretch (0 = absent slot)
//! ```
//!
//! A body ends where the next one starts, or at the end of the row. That gives the number of
//! dense bytes, and with it the length of the last stretch.
use super::alt_dense_sparse::{ENTRY, SPARSE, arrange, encode_table, split, u16_at};
use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};

pub struct AltDenseSparseSearch;

impl Bs1Format for AltDenseSparseSearch {
    fn name(&self) -> &'static str {
        "alt_dense_sparse_search"
    }
    fn describe(&self) -> &'static str {
        "alt_dense_sparse (uncompressed dense stretches and sparse postings per 65,536-slot region) with running totals in the stretch headers, so that one superblock is found by binary search."
    }
    fn encode(&self, _: u32, sb: u32, postings: &[Posting]) -> Encoded {
        Encoded {
            blocks: encode_table(postings, encode_region),
            superblocks: encode_table(&superblock_maxima(postings, sb), encode_region),
        }
    }
    fn decode_blocks(&self, _: u32, _: u32, enc: &Encoded) -> Vec<Posting> {
        decode_row(&enc.blocks)
    }
    fn decode_superblocks(&self, _: u32, _: u32, enc: &Encoded) -> Vec<Posting> {
        decode_row(&enc.superblocks)
    }
}

/// Bytes of one stretch header.
pub(crate) const HEADER: usize = 6;

/// One region's body plus its (P, N) counts.
fn encode_region(region: &[Posting]) -> (Vec<u8>, u16, u16) {
    let (cost, kinds) = split(region, SPARSE);
    let a = arrange(region, kinds);
    let mut body = Vec::new();
    let (mut sparse, mut dense) = (0usize, 0usize);
    for &(since_previous, first, last) in &a.stretches {
        sparse += usize::from(since_previous);
        // Fewer than 65,536 dense bytes come before a stretch, because it has a slot itself.
        for total in [sparse, usize::from(first), dense] {
            body.extend_from_slice(&u16::try_from(total).unwrap().to_le_bytes());
        }
        dense += usize::from(last - first) + 1;
    }
    for &(slot, _) in &a.sparse {
        body.extend_from_slice(&slot.to_le_bytes());
    }
    body.extend(a.sparse.iter().map(|&(_, value)| value));
    body.extend_from_slice(&a.dense);
    debug_assert_eq!(body.len() as u64, cost);
    // N fits: one dense stretch costs at most 65,542 bytes, so at most 21,847 postings of
    // 3 bytes can be sparse in a cheapest split.
    (
        body,
        u16::try_from(a.stretches.len()).unwrap(),
        u16::try_from(a.sparse.len()).unwrap(),
    )
}

/// Where the parts of one region's body are, as offsets from the row's start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Region {
    /// Region number: the high 16 bits of its ids.
    pub number: u32,
    /// Dense stretches (P) and sparse postings (N).
    pub stretches: usize,
    pub sparse: usize,
    /// Starts of the headers, sparse slots, sparse values and dense bytes; end of the body.
    pub headers_at: usize,
    pub slots_at: usize,
    pub values_at: usize,
    pub dense_at: usize,
    pub end: usize,
}

impl Region {
    /// From a table entry and the end of the body.
    #[inline(always)]
    pub fn parse(entry: &[u8], end: usize) -> Self {
        let stretches = usize::from(u16_at(entry, 6));
        let sparse = usize::from(u16_at(entry, 8));
        let headers_at = body_offset(entry);
        let slots_at = headers_at + HEADER * stretches;
        let values_at = slots_at + 2 * sparse;
        Self {
            number: u32::from(u16_at(entry, 0)),
            stretches,
            sparse,
            headers_at,
            slots_at,
            values_at,
            dense_at: values_at + sparse,
            end,
        }
    }
    /// Dense bytes of the region.
    #[inline(always)]
    pub fn dense(&self) -> usize {
        self.end - self.dense_at
    }
}

/// The body offset in a table entry.
#[inline(always)]
pub(crate) fn body_offset(entry: &[u8]) -> usize {
    u32::from_le_bytes([entry[2], entry[3], entry[4], entry[5]]) as usize
}

/// A stretch header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stretch {
    /// Sparse postings of the region before this stretch.
    pub sparse_before: usize,
    pub first: usize,
    /// Dense bytes of the region before this stretch.
    pub dense_before: usize,
}

impl Stretch {
    #[inline(always)]
    pub fn parse(h: &[u8]) -> Self {
        Self {
            sparse_before: usize::from(u16_at(h, 0)),
            first: usize::from(u16_at(h, 2)),
            dense_before: usize::from(u16_at(h, 4)),
        }
    }
}

/// Every region of a nonempty row.
pub(crate) fn regions(row: &[u8]) -> impl Iterator<Item = Region> + '_ {
    let count = usize::from(u16_at(row, 0));
    let entries = row[2..2 + ENTRY * count].as_chunks::<ENTRY>().0;
    (0..count).map(move |i| {
        let end = entries.get(i + 1).map_or(row.len(), |e| body_offset(e));
        Region::parse(&entries[i], end)
    })
}

fn decode_row(row: &[u8]) -> Vec<Posting> {
    let mut out = Vec::new();
    if row.is_empty() {
        return out;
    }
    for r in regions(row) {
        let origin = r.number << 16;
        let headers = row[r.headers_at..r.slots_at].as_chunks::<HEADER>().0;
        let slots = row[r.slots_at..r.values_at].as_chunks::<2>().0;
        let values = &row[r.values_at..r.dense_at];
        let dense = &row[r.dense_at..r.end];
        let pair = |i: usize| (origin + u32::from(u16::from_le_bytes(slots[i])), values[i]);
        let mut written = 0; // sparse postings already in `out`
        for (i, h) in headers.iter().enumerate() {
            let s = Stretch::parse(h);
            out.extend((written..s.sparse_before).map(pair));
            written = s.sparse_before;
            let next = headers.get(i + 1).map(|h| Stretch::parse(h).dense_before);
            let bytes = &dense[s.dense_before..next.unwrap_or(dense.len())];
            for (d, &value) in (origin + s.first as u32..).zip(bytes) {
                if value != 0 {
                    out.push((d, value));
                }
            }
        }
        out.extend((written..r.sparse).map(pair));
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::alt_dense_sparse::AltDenseSparse;
    use super::*;

    /// Two full regions and a third one that ends inside a superblock.
    pub(crate) const DOCS: u32 = 2 * 65_536 + 40;

    fn random(percent: u32, mut seed: u32) -> Vec<Posting> {
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 16
        };
        let mut p = Vec::new();
        for d in 0..DOCS {
            if next() % 100 < percent {
                p.push((d, (next() % 255 + 1) as u8));
            }
        }
        p
    }

    /// The end of a stretch, two sparse postings and the start of the next stretch, all in
    /// documents 6400..6432 and so in one superblock at 32, 64 and 128.
    pub(crate) fn mixed_superblock() -> Vec<Posting> {
        let docs = (6300..=6405).chain([6412, 6417]).chain(6424..6500);
        docs.map(|d| (d, (d % 255 + 1) as u8)).collect()
    }

    pub(crate) fn edge_lists() -> Vec<Vec<Posting>> {
        let run = |r: std::ops::Range<u32>| -> Vec<Posting> {
            r.map(|d| (d, (d % 255 + 1) as u8)).collect()
        };
        let mut lists = vec![
            vec![],
            vec![(0, 1)],
            vec![(65_535, 255)],
            vec![(65_536, 3)],
            vec![(DOCS - 1, 9)],
            run(0..65_536),
            run(0..DOCS),
            // No stretches at all.
            (0..DOCS).step_by(100).map(|d| (d, 7)).collect(),
            // Across a region boundary.
            run(65_500..65_600),
            // Covers whole superblocks.
            run(1000..3000),
            // The middle region is absent.
            [run(10..20), run(131_072..131_100)].concat(),
            mixed_superblock(),
        ];
        for percent in [1, 15, 33, 90] {
            lists.push(random(percent, percent + 1));
        }
        lists
    }

    fn encode(p: &[Posting]) -> Vec<u8> {
        encode_table(p, encode_region)
    }

    #[test]
    fn round_trips_with_the_length_of_alt_dense_sparse() {
        for list in edge_lists() {
            for sb in [32, 64, 128] {
                let enc = AltDenseSparseSearch.encode(DOCS, sb, &list);
                let old = AltDenseSparse.encode(DOCS, sb, &list);
                assert_eq!(enc.blocks.len(), old.blocks.len());
                assert_eq!(enc.superblocks.len(), old.superblocks.len());
                assert_eq!(AltDenseSparseSearch.decode_blocks(DOCS, sb, &enc), list);
                assert_eq!(
                    AltDenseSparseSearch.decode_superblocks(DOCS, sb, &enc),
                    superblock_maxima(&list, sb)
                );
            }
        }
    }

    #[test]
    fn exact_layout_of_running_totals() {
        // Sparse 3, stretch 100..=105 with a hole, sparse 500, stretch 700..=709, sparse 900.
        let mut p = vec![(3, 7)];
        p.extend([100, 101, 102, 104, 105].map(|d| (d, d as u8)));
        p.push((500, 6));
        p.extend((700..710).map(|d| (d, 1)));
        p.push((900, 8));
        let mut want = vec![1, 0, 0, 0, 12, 0, 0, 0, 2, 0, 3, 0];
        want.extend([1, 0, 100, 0, 0, 0]); // 1 sparse posting and 0 dense bytes before
        want.extend([2, 0, 188, 2, 6, 0]); // 2 sparse postings and 6 dense bytes before
        want.extend([3, 0, 244, 1, 132, 3]); // sparse slots 3, 500, 900
        want.extend([7, 6, 8]); // sparse values
        want.extend([100, 101, 102, 0, 104, 105]);
        want.extend([1; 10]);
        assert_eq!(encode(&p), want);
        assert_eq!(decode_row(&want), p);
    }

    #[test]
    fn full_region_is_one_stretch() {
        let p: Vec<_> = (0..65_536).map(|d| (d, 5)).collect();
        let row = encode(&p);
        let r: Vec<_> = regions(&row).collect();
        assert_eq!((r.len(), r[0].stretches, r[0].sparse), (1, 1, 0));
        assert_eq!(r[0].dense(), 65_536);
    }

    #[test]
    fn stretch_across_a_region_boundary_becomes_two() {
        let p: Vec<_> = (65_500..65_600).map(|d| (d, 5)).collect();
        let row = encode(&p);
        let r: Vec<_> = regions(&row).map(|r| (r.stretches, r.dense())).collect();
        assert_eq!(r, [(1, 36), (1, 64)]);
    }

    #[test]
    fn mixed_superblock_has_the_intended_split() {
        let row = encode(&mixed_superblock());
        let r = regions(&row).next().unwrap();
        assert_eq!((r.stretches, r.sparse), (2, 2));
        let second = Stretch::parse(&row[r.headers_at + HEADER..]);
        assert_eq!(second.first, 6424);
        assert_eq!((second.sparse_before, second.dense_before), (2, 106));
    }
}
