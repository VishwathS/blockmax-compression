//! `alt_dense_packed_sparse` with running totals and one skip entry per 32 sparse postings, so
//! that one superblock can be read without decoding its region from the start.
//!
//! In the style of the compressed sparse option of arXiv 2611.28555, from a one-line
//! description (not a reproduction). All integers are little-endian. A "slot" is a position
//! inside a region of 65,536 ids (documents, or superblock numbers at the superblock level).
//!
//! ```text
//! row (empty list: 0 bytes)
//!   u16 number of nonempty regions
//!   per region, 10 bytes: u16 region number, u32 body offset from row start,
//!                         u16 P (dense stretches), u16 N (all sparse postings of the region)
//!   per region, the body (it ends where the next one starts, or at the end of the row):
//!     (a) P stretch headers of 6 bytes, totals since the region's start:
//!         u16 sparse postings before it, u16 first slot, u16 dense bytes before it
//!     (b) one entry of 5 bytes per chunk of 32 sparse postings (the last may be shorter):
//!         u16 first slot, u8 widths (low 5 bits = gap width 0..=16, high 3 = value width - 1),
//!         u16 start of the chunk's bits, in units of 2 bytes from the start of (c)
//!     (c) the chunks, least significant bit first, each padded to 2 bytes:
//!         the gaps after the first posting, then all values
//!     (d) all dense bytes, stretch after stretch (0 = absent slot)
//! ```
//!
//! gap = slot - previous sparse slot - 1. A stretch ends where the dense total of the next one
//! starts. The last chunk's entry gives the end of (c), which is the start of (d).
use super::alt_dense_packed_sparse::{BitWriter, PRICE, get, width, widths};
use super::alt_dense_sparse::{ENTRY, HEADER, arrange, encode_table, split};
use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};

pub struct AltPackedSparseSkip;

impl Bs1Format for AltPackedSparseSkip {
    fn name(&self) -> &'static str {
        "alt_packed_sparse_skip"
    }
    fn describe(&self) -> &'static str {
        "A table of 65,536-slot regions, each alternating one-byte-per-slot dense stretches with sparse postings bit-packed in chunks of 32, with running totals and a 5-byte skip entry per chunk."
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

/// Bytes of one region table entry.
pub const TABLE_ENTRY: usize = ENTRY;
/// Bytes of one stretch header.
pub const STRETCH: usize = HEADER as usize;
/// Bytes of one chunk entry.
pub const CHUNK_ENTRY: usize = 5;
/// Sparse postings per chunk.
pub const CHUNK: usize = 32;

/// The u16 at byte `at`.
#[inline(always)]
pub fn half(bytes: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]))
}

/// Where the parts of one region are, in bytes from the row's start.
#[derive(Clone, Copy, Debug, Default)]
pub struct Region {
    /// Start of (a), (b) and (c).
    pub headers: usize,
    pub entries: usize,
    pub chunks: usize,
    /// End of the body.
    pub end: usize,
    pub stretches: usize,
    pub sparse: usize,
}

impl Region {
    /// `entry` is the region's table entry and `end` the end of its body.
    #[inline(always)]
    pub fn new(entry: &[u8], end: usize) -> Self {
        let headers = body_offset(entry);
        let (stretches, sparse) = (half(entry, 6), half(entry, 8));
        let entries = headers + STRETCH * stretches;
        Self {
            headers,
            entries,
            chunks: entries + CHUNK_ENTRY * sparse.div_ceil(CHUNK),
            end,
            stretches,
            sparse,
        }
    }
    pub fn chunk_count(&self) -> usize {
        self.sparse.div_ceil(CHUNK)
    }
    /// Postings in chunk `c`.
    #[inline(always)]
    pub fn chunk_len(&self, c: usize) -> usize {
        CHUNK.min(self.sparse - c * CHUNK)
    }
    /// Start of (d). `entry` reads the chunk entry at a byte position; it is asked for the
    /// last one, if there is any.
    #[inline(always)]
    pub fn dense(&self, entry: impl FnOnce(usize) -> ChunkEntry) -> usize {
        match self.chunk_count() {
            0 => self.chunks,
            n => {
                let last = entry(self.entries + CHUNK_ENTRY * (n - 1));
                self.chunks + last.start + last.bytes(self.chunk_len(n - 1))
            }
        }
    }
}

/// Body offset in a region table entry.
#[inline(always)]
pub fn body_offset(entry: &[u8]) -> usize {
    u32::from_le_bytes([entry[2], entry[3], entry[4], entry[5]]) as usize
}

#[derive(Clone, Copy, Debug)]
pub struct ChunkEntry {
    /// Slot of the chunk's first posting.
    pub first: usize,
    pub gap_bits: usize,
    pub value_bits: usize,
    /// Start of the chunk, in bytes from the start of (c).
    pub start: usize,
}

impl ChunkEntry {
    #[inline(always)]
    pub fn parse(entry: &[u8]) -> Self {
        let (gap_bits, value_bits) = widths(entry[2]);
        Self {
            first: half(entry, 0),
            gap_bits: gap_bits as usize,
            value_bits: value_bits as usize,
            start: 2 * half(entry, 3),
        }
    }
    /// Stored bytes of the chunk if it has `len` postings.
    #[inline(always)]
    pub fn bytes(&self, len: usize) -> usize {
        2 * ((len - 1) * self.gap_bits + len * self.value_bits).div_ceil(16)
    }
    /// Appends the `len` postings of the chunk stored in `bytes` as (slot, value). This is the
    /// plain bit-by-bit decoder; the timed reader has a faster one.
    pub fn unpack(&self, bytes: &[u8], len: usize, out: &mut Vec<(u16, u8)>) {
        let values = (len - 1) * self.gap_bits;
        let mut slot = self.first;
        for i in 0..len {
            if i > 0 {
                slot += 1 + get(bytes, (i - 1) * self.gap_bits, self.gap_bits as u32) as usize;
            }
            let value = get(bytes, values + i * self.value_bits, self.value_bits as u32);
            out.push((u16::try_from(slot).unwrap(), value as u8));
        }
    }
}

/// First index in `lo..hi` for which `before` is false (`before` is true, then false).
/// The steps depend only on `lo` and `hi`, and the result is used without a branch.
#[inline(always)]
pub fn partition(mut lo: usize, hi: usize, mut before: impl FnMut(usize) -> bool) -> usize {
    let mut len = hi - lo;
    if len == 0 {
        return lo;
    }
    while len > 1 {
        let step = len / 2;
        lo += step * usize::from(before(lo + step - 1));
        len -= step;
    }
    lo + usize::from(before(lo))
}

/// Parts (b) and (c) of one region.
fn pack(sparse: &[(u16, u8)]) -> (Vec<u8>, Vec<u8>) {
    let (mut entries, mut chunks) = (Vec::new(), Vec::new());
    for chunk in sparse.chunks(CHUNK) {
        let gaps: Vec<u32> = chunk
            .windows(2)
            .map(|p| u32::from(p[1].0 - p[0].0) - 1)
            .collect();
        let gap_bits = width(gaps.iter().copied().max().unwrap_or(0));
        // Values are nonzero, so this is at least 1.
        let value_bits = width(chunk.iter().map(|p| u32::from(p.1)).max().unwrap());
        entries.extend_from_slice(&chunk[0].0.to_le_bytes());
        entries.push(u8::try_from(gap_bits | (value_bits - 1) << 5).unwrap());
        entries.extend_from_slice(&u16::try_from(chunks.len() / 2).unwrap().to_le_bytes());
        let mut bits = BitWriter::default();
        for gap in gaps {
            bits.put(gap, gap_bits);
        }
        for &(_, value) in chunk {
            bits.put(u32::from(value), value_bits);
        }
        chunks.extend(bits.finish());
        chunks.resize(chunks.len().next_multiple_of(2), 0);
    }
    (entries, chunks)
}

/// One region's body plus its (P, N) counts.
fn encode_region(region: &[Posting]) -> (Vec<u8>, u16, u16) {
    let (_, kinds) = split(region, PRICE);
    let a = arrange(region, kinds);
    let mut body = Vec::new();
    let (mut sparse, mut dense) = (0usize, 0usize);
    for &(before, first, last) in &a.stretches {
        sparse += usize::from(before); // `arrange` counts from the previous stretch
        body.extend_from_slice(&u16::try_from(sparse).unwrap().to_le_bytes());
        body.extend_from_slice(&first.to_le_bytes());
        body.extend_from_slice(&u16::try_from(dense).unwrap().to_le_bytes());
        dense += usize::from(last - first) + 1;
    }
    assert_eq!(dense, a.dense.len());
    let (entries, chunks) = pack(&a.sparse);
    body.extend_from_slice(&entries);
    body.extend_from_slice(&chunks);
    body.extend_from_slice(&a.dense);
    // The split never costs more than one dense stretch (65,542), at 2 per sparse posting, so
    // there are at most 32,771 sparse postings.
    (
        body,
        u16::try_from(a.stretches.len()).unwrap(),
        u16::try_from(a.sparse.len()).unwrap(),
    )
}

fn decode_row(row: &[u8]) -> Vec<Posting> {
    let mut out = Vec::new();
    if row.is_empty() {
        return out;
    }
    let table = row[2..2 + TABLE_ENTRY * half(row, 0)]
        .as_chunks::<TABLE_ENTRY>()
        .0;
    for (i, entry) in table.iter().enumerate() {
        let origin = (half(entry, 0) as u32) << 16;
        let end = table.get(i + 1).map_or(row.len(), |e| body_offset(e));
        let r = Region::new(entry, end);
        let mut pairs = Vec::with_capacity(r.sparse);
        for c in 0..r.chunk_count() {
            let e = ChunkEntry::parse(&row[r.entries + CHUNK_ENTRY * c..][..CHUNK_ENTRY]);
            let bytes = &row[r.chunks + e.start..][..e.bytes(r.chunk_len(c))];
            e.unpack(bytes, r.chunk_len(c), &mut pairs);
        }
        let dense = &row[r.dense(|at| ChunkEntry::parse(&row[at..at + CHUNK_ENTRY]))..end];
        let headers = row[r.headers..r.entries].as_chunks::<STRETCH>().0;
        let mut pairs = pairs
            .into_iter()
            .map(|(slot, value)| (origin + u32::from(slot), value));
        let mut written = 0; // sparse postings already in `out`
        for (k, h) in headers.iter().enumerate() {
            out.extend(pairs.by_ref().take(half(h, 0) - written));
            written = half(h, 0);
            let stop = headers.get(k + 1).map_or(dense.len(), |next| half(next, 4));
            let first = origin + half(h, 2) as u32;
            for (i, &value) in dense[half(h, 4)..stop].iter().enumerate() {
                if value != 0 {
                    out.push((first + i as u32, value));
                }
            }
        }
        out.extend(pairs);
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Count, one table entry.
    const ONE_REGION: usize = 2 + TABLE_ENTRY;

    fn check_row(p: &[Posting]) -> Vec<u8> {
        let row = encode_table(p, encode_region);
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

    /// (documents, lists): the cases that the format's and the readers' tests share.
    pub(crate) fn edge_lists() -> (u32, Vec<Vec<Posting>>) {
        let docs = 200_000;
        let value = |d: u32| (d.wrapping_mul(2_654_435_761) >> 24) as u8 % 255 + 1;
        let list = |ids: &mut dyn Iterator<Item = u32>| ids.map(|d| (d, value(d))).collect();
        let mut lists: Vec<Vec<Posting>> = vec![
            vec![],
            vec![(0, 1)],
            vec![(65_535, 255)],
            vec![(65_536, 7)],
            vec![(docs - 1, 255)],
            // The widest gap, and gaps on both sides of a region boundary.
            vec![(0, 255), (65_535, 1), (65_536, 2), (131_071, 3)],
            list(&mut (0..65_536)),
            list(&mut (0..docs)),
            // A stretch over a region boundary.
            list(&mut (65_500..65_600)),
            // Superblock 320.. holds the end of a stretch, one sparse posting, a new stretch.
            list(&mut (300..330).chain([337]).chain(345..400)),
            // Up to 43 sparse postings per superblock of 128, so chunks end inside superblocks.
            list(&mut (0..docs).step_by(3)),
            // Every kind of neighbourhood: stretches of many lengths between sparse postings.
            list(&mut (0..150).flat_map(|k| {
                let first = 1300 * k;
                (first..first + 5 + k).chain((first + 400..first + 400 + 20 * k % 700).step_by(4))
            })),
        ];
        // Isolated postings: around the chunk size, and with every gap width.
        for n in [1, 31, 32, 33, 64] {
            lists.push(list(&mut (0..n).map(|i| 9 + 100 * i)));
        }
        for bits in 2..16 {
            lists.push(list(
                &mut (0..40)
                    .map(|i| (i << bits) + i % 3)
                    .take_while(|&d| d < docs),
            ));
        }
        // Every value width.
        for bits in 1..=8 {
            let top = 255u8 >> (8 - bits);
            lists.push((0..100).map(|i| (50 * i, 1 + value(i) % top)).collect());
        }
        for percent in [1, 10, 33, 50, 90] {
            lists.push(random(docs, percent, percent));
        }
        (docs, lists)
    }

    #[test]
    fn edge_cases_round_trip() {
        let (docs, lists) = edge_lists();
        for p in &lists {
            for sb in [32, 64, 128] {
                let enc = AltPackedSparseSkip.encode(docs, sb, p);
                assert_eq!(AltPackedSparseSkip.decode_blocks(docs, sb, &enc), *p);
                assert_eq!(
                    AltPackedSparseSkip.decode_superblocks(docs, sb, &enc),
                    superblock_maxima(p, sb)
                );
            }
        }
    }

    #[test]
    fn empty_and_single() {
        assert!(check_row(&[]).is_empty());
        // No gap; the value is padded to 2 bytes.
        assert_eq!(check_row(&[(0, 1)])[ONE_REGION..], [0, 0, 0, 0, 0, 1, 0]);
        assert_eq!(
            check_row(&[(65_535, 255)])[ONE_REGION..],
            [255, 255, 7 << 5, 0, 0, 255, 0]
        );
    }

    #[test]
    fn hand_written_bytes() {
        // One sparse posting, a dense stretch 100..=109 with a hole, one more sparse posting.
        let mut p = vec![(3, 7)];
        p.extend([100, 101, 102, 104, 105, 106, 107, 108, 109].map(|d| (d, d as u8)));
        p.push((900, 8));
        let mut want = vec![1, 0, 0, 0, 12, 0, 0, 0, 1, 0, 2, 0];
        want.extend([1, 0, 100, 0, 0, 0]); // stretch header
        want.extend([3, 0, 10 | 3 << 5, 0, 0]); // chunk entry
        want.extend([0x80, 0x1f, 0x02, 0x00]); // 896 (10 bits), 7, 8 (4 bits each)
        want.extend([100, 101, 102, 0, 104, 105, 106, 107, 108, 109]); // dense bytes
        assert_eq!(check_row(&p), want);
    }

    #[test]
    fn totals_run_from_the_region_start() {
        // Twice: 2 sparse postings, then a stretch of 40.
        let one = |o: u32| [o, o + 50].into_iter().chain(o + 300..o + 340);
        let p: Vec<_> = one(0).chain(one(1000)).map(|d| (d, 1)).collect();
        let row = check_row(&p);
        assert_eq!((half(&row, 8), half(&row, 10)), (2, 4));
        let headers: Vec<_> = (0..6).map(|i| half(&row, ONE_REGION + 2 * i)).collect();
        assert_eq!(headers, [2, 300, 0, 4, 1300, 40]);
    }

    #[test]
    fn full_region_and_region_boundary() {
        let p: Vec<_> = (0..65_536).map(|d| (d, (d % 255 + 1) as u8)).collect();
        assert_eq!(check_row(&p).len(), ONE_REGION + 6 + 65_536);
        let p: Vec<_> = (65_500..65_600).map(|d| (d, 5)).collect();
        let row = check_row(&p);
        assert_eq!(half(&row, 0), 2);
        assert_eq!(row.len(), 2 + 2 * TABLE_ENTRY + 2 * 6 + 100);
    }

    #[test]
    fn chunk_sizes() {
        for n in [1usize, 31, 32, 33, 64] {
            // Every gap is 99 (7 bits) and every value 3 (2 bits).
            let p: Vec<_> = (0..n as u32).map(|i| (i * 100, 3)).collect();
            let row = check_row(&p);
            let bytes = |len: usize| 5 + 2 * ((len - 1) * 7 + len * 2).div_ceil(16);
            let full = n / 32 * bytes(32);
            let rest = if n % 32 > 0 { bytes(n % 32) } else { 0 };
            assert_eq!(row.len(), ONE_REGION + full + rest);
        }
    }

    #[test]
    fn partition_equals_a_plain_scan() {
        for lo in 0..3 {
            for hi in lo..40 {
                for cut in lo..=hi {
                    let got = partition(lo, hi, |i| {
                        assert!((lo..hi).contains(&i));
                        i < cut
                    });
                    assert_eq!(got, cut);
                }
            }
        }
    }
}
