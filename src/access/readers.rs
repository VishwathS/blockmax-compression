//! One counting reader per layout, written from the bytes each format stores.
//!
//! `pef`, `t56_fdir`, `simdbp` and `bic_pfor32_sbp_res_dir` had no one-superblock reader
//! before; these use only what the formats already store.

use super::probe::{Level, Probe};
use super::{Cursor, Geometry, Layout, MaximaRead};
use crate::SimdBp256;
use crate::bs1::formats::bic_pfor32_sbd_dir::{patched_bits, unpack, width, word};
use crate::bs1::formats::bic_vpack32_sbd::{Reader, decode_bic};
use crate::bs1::formats::t56_bitmap::decode_group;
use crate::bs1::{Bs1Format, Posting, formats};
use crate::simdbp::Kernel;
use Level::{Documents, Superblocks};

/// The simulated layouts, in the order of the output tables.
pub const ALL: &[&dyn Layout] = &[
    &Simdbp,
    &Pef,
    &SbContainers,
    &T56Fdir,
    &Bic { nested: false },
    &Bic { nested: true },
];

const GROUP: usize = 256;

impl Geometry {
    pub(super) fn superblocks(self) -> usize {
        self.docs.div_ceil(self.sb) as usize
    }
    /// Documents of superblock `j`.
    pub(super) fn span(self, j: u32) -> (u32, u32) {
        (
            j * self.sb,
            (j * self.sb).saturating_add(self.sb).min(self.docs),
        )
    }
}

// ---------------------------------------------------------------- dense SIMDBP

/// Dense SIMDBP, read as Parker's `Decompressor` does
/// (`hierarchical_pruning/src/index/compress_simdbp.rs`): `init` unpacks the 4-bit width of
/// every group of the row and sums them into offsets, because no offset is stored. Then
/// `decompress_block` unpacks a whole group and keeps it. An empty group still produces 256
/// zeros but reads no payload.
pub struct Simdbp;

struct SimdbpRow {
    level: Level,
    n: usize,
    /// Width and payload start of every group; empty until the first read.
    groups: Vec<(u8, u32)>,
    charged: bool,
    group: Option<usize>,
    values: [u16; GROUP],
}

impl SimdbpRow {
    fn new(level: Level, n: usize) -> Self {
        Self {
            level,
            n,
            groups: Vec::new(),
            charged: false,
            group: None,
            values: [0; GROUP],
        }
    }
    fn load(&mut self, p: &mut Probe, g: usize) {
        if !self.charged {
            // `forget` keeps the parsed widths but pays for reading them again.
            let bytes = p.get(self.level, 0..SimdBp256::headers_len(self.n));
            p.items.directory += self.n.div_ceil(GROUP) as u64;
            self.charged = true;
            if self.groups.is_empty() {
                let kernel = Kernel::best(16);
                let mut at = bytes.len();
                for header in bytes.chunks(SimdBp256::HEADER_BYTES) {
                    let mut widths = [0u16; GROUP];
                    kernel.unpack(16, 4, &words(header), &mut widths);
                    for w in widths {
                        self.groups.push((w as u8, at as u32));
                        at += SimdBp256::group_data_bytes(usize::from(w));
                    }
                }
            }
        }
        if self.group == Some(g) {
            return;
        }
        self.group = Some(g);
        p.items.impacts += GROUP.min(self.n - g * GROUP) as u64;
        let (w, at) = self.groups[g];
        self.values.fill(0);
        if w > 0 {
            let at = at as usize;
            let end = at + SimdBp256::group_data_bytes(usize::from(w));
            let data = p.get(self.level, at..end);
            Kernel::best(16).unpack(16, usize::from(w), &words(data), &mut self.values);
        }
    }
}

fn words(bytes: &[u8]) -> Vec<u16> {
    let pairs = bytes.as_chunks::<2>().0;
    pairs.iter().map(|&b| u16::from_le_bytes(b)).collect()
}

impl Layout for Simdbp {
    fn format(&self) -> &'static dyn Bs1Format {
        &formats::simdbp::Simdbp
    }
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
        let n = g.superblocks();
        let mut row = SimdbpRow::new(Superblocks, n);
        let mut out = Vec::new();
        for i in 0..n.div_ceil(GROUP) {
            row.load(p, i);
            for (k, &v) in row.values.iter().enumerate().filter(|x| *x.1 != 0) {
                out.push(((i * GROUP + k) as u32, v as u8));
            }
        }
        out
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        Box::new((g, SimdbpRow::new(Documents, g.docs as usize)))
    }
}

impl Cursor for (Geometry, SimdbpRow) {
    fn read(&mut self, p: &mut Probe, j: u32, out: &mut Vec<Posting>) {
        // A superblock has at most 128 documents, so it lies in one group.
        let (start, end) = self.0.span(j);
        self.1.load(p, start as usize / GROUP);
        for d in start..end {
            let v = self.1.values[d as usize % GROUP];
            if v != 0 {
                out.push((d, v as u8));
            }
        }
    }
    fn forget(&mut self) {
        self.1.charged = false;
        self.1.group = None;
    }
}

// ---------------------------------------------------------------- pef

/// Partitioned Elias-Fano (`lab::pef`, `PartitionedEf::to_bytes`). The four fields stored per
/// partition (last document, rank, bit offset, kind) act as a directory: binary search on the
/// last documents, then a scan inside the partition from a sampled rank or select.
pub struct Pef;

struct PefPartition {
    k: usize,
    base: u32,
    upper: u32,
    /// Postings before the partition, and in it.
    rank: usize,
    n: usize,
    bit: usize,
    kind: u8,
}

struct PefCursor {
    g: Geometry,
    /// Partitions, bit stream start, values start.
    header: Option<(usize, usize, usize)>,
    part: Option<PefPartition>,
}

const PEF_HEADER: usize = 12;

impl PefCursor {
    fn partition(p: &mut Probe, parts: usize, k: usize) -> PefPartition {
        let field = |list: usize, i: usize| PEF_HEADER + 4 * (list * parts + i);
        let upper = p.u32(Documents, field(0, k));
        let (base, rank) = if k == 0 {
            (0, 0)
        } else {
            let base = p.u32(Documents, field(0, k - 1)) + 1;
            (base, p.u32(Documents, field(1, k - 1)) as usize)
        };
        let n = p.u32(Documents, field(1, k)) as usize - rank;
        let bit = p.u32(Documents, field(2, k)) as usize;
        let at = PEF_HEADER + 12 * parts + k;
        let kind = p.get(Documents, at..at + 1)[0];
        p.items.directory += 1;
        PefPartition {
            k,
            base,
            upper,
            rank,
            n,
            bit,
            kind,
        }
    }

    /// Pushes the partition-local positions in `x0..x1` and returns the rank (inside the
    /// partition) of the first one.
    fn scan(
        p: &mut Probe,
        bits: usize,
        q: &PefPartition,
        x0: usize,
        x1: usize,
        out: &mut Vec<usize>,
    ) -> usize {
        let start = 8 * bits + q.bit;
        let u = (q.upper - q.base) as usize + 1;
        match q.kind {
            0 => {
                out.extend(x0..x1);
                p.items.positions += (x1 - x0) as u64;
                x0
            }
            1 => {
                let block = x0 / 256;
                let bitmap = start + 16 * ((u - 1) / 256);
                let mut rank = 0;
                if block > 0 {
                    rank = p.bits(Documents, start + 16 * (block - 1), 16) as usize;
                    p.items.directory += 1;
                }
                let mut at = 256 * block;
                while at < x0 {
                    let w = (x0 - at).min(56);
                    rank += p.bits(Documents, bitmap + at, w).count_ones() as usize;
                    at += w;
                }
                while at < x1 {
                    let w = (x1 - at).min(56);
                    let mut word = p.bits(Documents, bitmap + at, w);
                    while word != 0 {
                        out.push(at + word.trailing_zeros() as usize);
                        word &= word - 1;
                    }
                    at += w;
                }
                p.items.positions += out.len() as u64;
                rank
            }
            kind => {
                let l = usize::from(kind - 2);
                let zeros = ((u - 1) >> l) + 1;
                let lows = start + 16 * ((zeros - 1) / 64);
                let highs = lows + q.n * l;
                let len = q.n + zeros;
                let (h0, h1) = (x0 >> l, (x1 - 1) >> l);
                // Find where bucket h0 starts: just after zero number h0 - 1.
                let mut at = 0;
                let mut bucket = 0;
                if h0 > 64 {
                    let s = (h0 - 1) / 64;
                    at = p.bits(Documents, start + 16 * (s - 1), 16) as usize;
                    bucket = 64 * s; // the bit at `at` is this bucket's closing zero
                    p.items.directory += 1;
                }
                let mut first = None;
                // Bits are read a byte at a time.
                while at < len {
                    let w = (8 - (highs + at) % 8).min(len - at);
                    let word = p.bits(Documents, highs + at, w);
                    for i in 0..w {
                        if word >> i & 1 == 0 {
                            bucket += 1;
                            if bucket > h1 {
                                return first.unwrap_or(0);
                            }
                        } else if bucket >= h0 {
                            let rank = at + i - bucket;
                            let low = p.bits(Documents, lows + rank * l, l) as usize;
                            p.items.positions += 1;
                            let x = bucket << l | low;
                            if x >= x1 {
                                return first.unwrap_or(0);
                            }
                            if x >= x0 {
                                first.get_or_insert(rank);
                                out.push(x);
                            }
                        }
                    }
                    at += w;
                }
                first.unwrap_or(0)
            }
        }
    }
}

impl Cursor for PefCursor {
    fn read(&mut self, p: &mut Probe, j: u32, out: &mut Vec<Posting>) {
        let (start, end) = self.g.span(j);
        let (parts, bits, values) = *self.header.get_or_insert_with(|| {
            let h = p.get(Documents, 0..PEF_HEADER);
            let parts = word(h, 0) as usize;
            let bits = PEF_HEADER + 13 * parts;
            (parts, bits, bits + (word(h, 8) as usize).div_ceil(8))
        });
        if !matches!(&self.part, Some(q) if q.base <= start && start <= q.upper) {
            // First partition whose last document is at or after `start`.
            let (mut lo, mut hi) = (0, parts);
            while lo < hi {
                let mid = (lo + hi) / 2;
                p.items.directory += 1;
                if p.u32(Documents, PEF_HEADER + 4 * mid) < start {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            if lo == parts {
                return;
            }
            self.part = Some(Self::partition(p, parts, lo));
        }
        loop {
            let q = self.part.as_ref().unwrap();
            if q.base >= end {
                return;
            }
            let x0 = start.saturating_sub(q.base) as usize;
            let x1 = (end.min(q.upper + 1) - q.base) as usize;
            let mut found = Vec::new();
            let rank = q.rank + Self::scan(p, bits, q, x0, x1, &mut found);
            if !found.is_empty() {
                let vals = p.get(Documents, values + rank..values + rank + found.len());
                p.items.impacts += found.len() as u64;
                out.extend(
                    found
                        .iter()
                        .zip(vals)
                        .map(|(&x, &v)| (q.base + x as u32, v)),
                );
            }
            if q.upper + 1 >= end || q.k + 1 == parts {
                return;
            }
            self.part = Some(Self::partition(p, parts, q.k + 1));
        }
    }
    fn forget(&mut self) {
        self.header = None;
        self.part = None;
    }
}

impl Layout for Pef {
    fn format(&self) -> &'static dyn Bs1Format {
        &formats::pef::PefBoth
    }
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
        let bytes = p.get(Superblocks, 0..p.len(Superblocks));
        let out = formats::pef::read(g.superblocks(), bytes);
        p.items.directory += u64::from(word(bytes, 0));
        p.items.positions += out.len() as u64;
        p.items.impacts += out.len() as u64;
        out
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        Box::new(PefCursor {
            g,
            header: None,
            part: None,
        })
    }
}

// ---------------------------------------------------------------- sb_containers

/// Containers per superblock. The cursor keeps the current chunk's superblock numbers and
/// counts (256 superblocks), so later reads in it touch only a container and its values.
pub struct SbContainers;

const ENTRY: usize = 11;

struct Chunk {
    number: u32,
    locals: Vec<u8>,
    counts: Vec<u8>,
    blocks_at: usize,
}

struct ContainerCursor {
    g: Geometry,
    entries: Option<usize>,
    chunk: Option<Chunk>,
    /// Chunk number known to be absent.
    absent: Option<u32>,
}

/// Superblock numbers of a chunk with `n` of them whose body starts at `at`.
fn chunk_numbers(p: &mut Probe, at: usize, n: usize) -> (Vec<u8>, usize) {
    if n < 32 {
        return (p.get(Superblocks, at..at + n).to_vec(), at + n);
    }
    let bitmap = p.get(Superblocks, at..at + 32);
    let set = (0..=255u8).filter(|&i| bitmap[usize::from(i) / 8] >> (i % 8) & 1 == 1);
    (set.collect(), at + 32)
}

impl Cursor for ContainerCursor {
    fn read(&mut self, p: &mut Probe, j: u32, out: &mut Vec<Posting>) {
        if p.len(Superblocks) == 0 {
            return;
        }
        let sb = self.g.sb as usize;
        let number = j / 256;
        if self.absent == Some(number) {
            return;
        }
        if self.chunk.as_ref().is_none_or(|c| c.number != number) {
            let entries = *self.entries.get_or_insert_with(|| {
                usize::from(u16::from_le_bytes(
                    p.get(Superblocks, 0..2).try_into().unwrap(),
                ))
            });
            let (mut lo, mut hi) = (0, entries);
            let mut found = None;
            while lo < hi {
                let mid = (lo + hi) / 2;
                let at = 2 + ENTRY * mid;
                let e = p.get(Superblocks, at..at + 2);
                p.items.directory += 1;
                match u32::from(u16::from_le_bytes([e[0], e[1]])).cmp(&number) {
                    std::cmp::Ordering::Less => lo = mid + 1,
                    std::cmp::Ordering::Greater => hi = mid,
                    std::cmp::Ordering::Equal => {
                        found = Some(at);
                        break;
                    }
                }
            }
            let Some(at) = found else {
                self.absent = Some(number);
                return;
            };
            let e = p.get(Superblocks, at..at + ENTRY);
            let n = usize::from(e[2]) + 1;
            let (locals, maxima_at) = chunk_numbers(p, word(e, 3) as usize, n);
            // Skips the n maxima. Every count is needed to find where the values start.
            let counts = p
                .get(Superblocks, maxima_at + n..maxima_at + 2 * n)
                .to_vec();
            p.items.positions += n as u64;
            p.items.directory += n as u64;
            self.chunk = Some(Chunk {
                number,
                locals,
                counts,
                blocks_at: word(e, 7) as usize,
            });
        }
        let c = self.chunk.as_ref().unwrap();
        let Ok(rank) = c.locals.binary_search(&((j % 256) as u8)) else {
            return;
        };
        let docs = |c: &u8| usize::from(*c) + 1;
        let size = |c: &u8| docs(c).min(sb / 8);
        let k = docs(&c.counts[rank]);
        let at = c.blocks_at + c.counts[..rank].iter().map(size).sum::<usize>();
        let values_at = c.blocks_at
            + c.counts.iter().map(size).sum::<usize>()
            + c.counts[..rank].iter().map(docs).sum::<usize>();
        let container = p.get(Documents, at..at + size(&c.counts[rank]));
        let values = p.get(Documents, values_at..values_at + k);
        p.items.positions += k as u64;
        p.items.impacts += k as u64;
        let origin = j * self.g.sb;
        if k < sb / 8 {
            let list = container.iter().zip(values);
            out.extend(list.map(|(&x, &v)| (origin + u32::from(x), v)));
        } else {
            let set = (0..sb).filter(|&i| container[i / 8] >> (i % 8) & 1 == 1);
            out.extend(set.zip(values).map(|(x, &v)| (origin + x as u32, v)));
        }
    }
    fn forget(&mut self) {
        self.entries = None;
        self.chunk = None;
        self.absent = None;
    }
}

impl Layout for SbContainers {
    fn format(&self) -> &'static dyn Bs1Format {
        &formats::sb_containers::SbContainers
    }
    fn read_maxima(&self, _: Geometry, p: &mut Probe) -> Vec<Posting> {
        let mut out = Vec::new();
        if p.len(Superblocks) == 0 {
            return out;
        }
        let count = p.get(Superblocks, 0..2);
        let count = usize::from(u16::from_le_bytes([count[0], count[1]]));
        let entries = p.get(Superblocks, 2..2 + ENTRY * count);
        for e in entries.chunks(ENTRY) {
            let number = u32::from(u16::from_le_bytes([e[0], e[1]]));
            let n = usize::from(e[2]) + 1;
            let (locals, at) = chunk_numbers(p, word(e, 3) as usize, n);
            let maxima = p.get(Superblocks, at..at + n);
            p.items.directory += 1;
            p.items.positions += n as u64;
            p.items.impacts += n as u64;
            let list = locals.iter().zip(maxima);
            out.extend(list.map(|(&l, &m)| (256 * number + u32::from(l), m)));
        }
        out
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        Box::new(ContainerCursor {
            g,
            entries: None,
            chunk: None,
            absent: None,
        })
    }
}

// ---------------------------------------------------------------- t56_fdir

/// T56 groups with a fixed 100-byte record per 32 groups. The place of a record follows from
/// the group number, so there is no search. The cursor keeps the last decoded group.
pub struct T56Fdir;

const T56_HEADER: usize = 16;
const RECORD: usize = 100;

fn t56_payload_start(slots: usize) -> usize {
    T56_HEADER + RECORD * slots.div_ceil(GROUP).div_ceil(32)
}

/// Payload bytes of a group with this kind byte.
fn t56_len(kind: u8) -> usize {
    match kind {
        0..=8 => 32 * usize::from(kind),
        _ => 2 * usize::from(kind - 8),
    }
}

/// Decodes a non-empty group whose payload starts at `at`, and counts it.
fn t56_group(
    p: &mut Probe,
    level: Level,
    at: usize,
    kind: u8,
    origin: u32,
    out: &mut Vec<Posting>,
) {
    let data = p.get(level, at..at + t56_len(kind));
    if kind > 8 {
        p.items.positions += u64::from(kind - 8);
        p.items.impacts += u64::from(kind - 8);
    } else {
        p.items.impacts += GROUP as u64;
    }
    decode_group(data, kind, origin, Kernel::best(16), out);
}

struct T56Cursor {
    g: Geometry,
    group: Option<u32>,
    postings: Vec<Posting>,
}

impl Cursor for T56Cursor {
    fn read(&mut self, p: &mut Probe, j: u32, out: &mut Vec<Posting>) {
        let (start, end) = self.g.span(j);
        let group = start / GROUP as u32;
        if self.group != Some(group) {
            self.group = Some(group);
            self.postings.clear();
            let record = T56_HEADER + RECORD * (group as usize / 32);
            let slot = group as usize % 32;
            let kind = p.get(Documents, record + 4 + slot..record + 5 + slot)[0];
            p.items.directory += 1;
            if kind != 0 {
                let base = p.u32(Documents, record) as usize;
                let at = record + 36 + 2 * slot;
                let offset = p.get(Documents, at..at + 2);
                let offset = usize::from(u16::from_le_bytes([offset[0], offset[1]]));
                let at = t56_payload_start(self.g.docs as usize) + 2 * (base + offset);
                let origin = group * GROUP as u32;
                t56_group(p, Documents, at, kind, origin, &mut self.postings);
            }
        }
        let inside = self.postings.iter().filter(|x| x.0 >= start && x.0 < end);
        out.extend(inside);
    }
    fn forget(&mut self) {
        self.group = None;
    }
}

impl Layout for T56Fdir {
    fn format(&self) -> &'static dyn Bs1Format {
        &formats::t56_fdir::T56Fdir
    }
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
        let payload = t56_payload_start(g.superblocks());
        let directory = p.get(Superblocks, T56_HEADER..payload);
        let groups = g.superblocks().div_ceil(GROUP);
        p.items.directory += groups as u64;
        let mut out = Vec::new();
        for i in 0..groups {
            let record = &directory[RECORD * (i / 32)..][..RECORD];
            let (slot, kind) = (i % 32, record[4 + i % 32]);
            if kind != 0 {
                let offset = u16::from_le_bytes([record[36 + 2 * slot], record[37 + 2 * slot]]);
                let at = payload + 2 * (word(record, 0) as usize + usize::from(offset));
                t56_group(p, Superblocks, at, kind, (i * GROUP) as u32, &mut out);
            }
        }
        out
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        Box::new(T56Cursor {
            g,
            group: None,
            postings: Vec::new(),
        })
    }
}

// ---------------------------------------------------------------- bic_pfor32_sb{d,p}_res_dir

/// Interpolative positions in frames of 128, patched residuals in chunks of 32, and a 16-byte
/// directory entry per frame. `nested` = `bic_pfor32_sbp_res_dir`, which wraps the superblock
/// level and adds the coded superblock numbers. A residual needs the superblock's maximum,
/// so every one-superblock read fetches that maximum again. The cursor keeps the last frame.
pub struct Bic {
    pub nested: bool,
}

const FRAME: usize = 128;

fn varint(p: &mut Probe, level: Level, at: &mut usize) -> u32 {
    let (mut x, mut shift) = (0, 0);
    loop {
        let b = p.get(level, *at..*at + 1)[0];
        *at += 1;
        x |= u32::from(b & 127) << shift;
        if b < 128 {
            return x;
        }
        shift += 7;
    }
}

/// Decodes one frame of `docs.len()` positions at `*at`, none below `lo`.
fn bic_frame(p: &mut Probe, level: Level, at: &mut usize, lo: u32, docs: &mut [u32]) {
    let last = lo + varint(p, level, at);
    let len = varint(p, level, at) as usize;
    let payload = p.get(level, *at..*at + len);
    *at += len;
    p.items.positions += docs.len() as u64;
    let (tail, prefix) = docs.split_last_mut().unwrap();
    *tail = last;
    decode_bic(prefix, lo, last, &mut Reader::new(payload));
}

/// Decodes a whole position stream (count, then frames). Returns the byte after it.
fn bic_positions(p: &mut Probe, level: Level, mut at: usize) -> (Vec<u32>, usize) {
    let mut docs = vec![0; p.u32(level, at) as usize];
    at += 4;
    let mut lo = 0;
    for frame in docs.chunks_mut(FRAME) {
        bic_frame(p, level, &mut at, lo, frame);
        lo = frame.last().unwrap() + 1;
    }
    (docs, at)
}

/// Bits of a patched chunk of `n` values.
fn chunk_bits(h: u8, n: usize) -> usize {
    patched_bits(h) - (32 - n) * usize::from(h & 15)
}

#[derive(Clone, Copy)]
struct BicHeader {
    /// Postings, chunk headers start, chunk payload start (documents level).
    n: usize,
    headers: usize,
    payload: usize,
    /// Start of the packed maxima, their count, and the byte after the baseline's stream.
    maxima: usize,
    m: usize,
    end: usize,
}

struct Frame {
    i: usize,
    /// Last document of the previous frame + 1.
    lo: u32,
    docs: Vec<u32>,
    /// Occupied superblocks before the one holding the first document.
    rank: u32,
    value_bit: usize,
    headers: Vec<u8>,
    residuals: [Option<Vec<Posting>>; 4],
}

struct BicCursor {
    g: Geometry,
    nested: bool,
    header: Option<BicHeader>,
    frame: Option<Frame>,
}

impl BicCursor {
    fn frames(p: &Probe, n: usize) -> (usize, usize) {
        let frames = n.div_ceil(FRAME);
        (frames, p.len(Documents) - 16 * frames)
    }

    fn load_header(&self, p: &mut Probe) -> BicHeader {
        let n = p.u32(Documents, 0) as usize;
        let (frames, dir) = Self::frames(p, n);
        // The value area starts after the last frame: read that frame's length prefix.
        let mut at = p.u32(Documents, dir + 16 * (frames - 1) + 4) as usize;
        varint(p, Documents, &mut at);
        let len = varint(p, Documents, &mut at) as usize;
        let headers = at + len;
        let (maxima, end) = if self.nested {
            let inner = p.u32(Superblocks, 0) as usize;
            (4, 4 + inner)
        } else {
            (0, p.len(Superblocks))
        };
        let m = p.u32(Superblocks, end - 4) as usize;
        p.items.directory += 1;
        BicHeader {
            n,
            headers,
            payload: headers + n.div_ceil(32),
            maxima,
            m,
            end,
        }
    }

    fn load_frame(p: &mut Probe, h: BicHeader, i: usize) -> Frame {
        let (_, dir) = Self::frames(p, h.n);
        let e = p.get(Documents, dir + 16 * i..dir + 16 * i + 16);
        p.items.directory += 1;
        let lo = if i == 0 {
            0
        } else {
            p.u32(Documents, dir + 16 * (i - 1)) + 1
        };
        let mut docs = vec![0; FRAME.min(h.n - FRAME * i)];
        let mut at = word(e, 4) as usize;
        bic_frame(p, Documents, &mut at, lo, &mut docs);
        Frame {
            i,
            lo,
            docs,
            rank: word(e, 12),
            value_bit: word(e, 8) as usize,
            headers: Vec::new(),
            residuals: Default::default(),
        }
    }

    /// Maximum number `rank` among the occupied superblocks.
    fn maximum(p: &mut Probe, h: BicHeader, rank: usize) -> u8 {
        let samples = h.end - 4 * h.m.div_ceil(256);
        let c = rank / 32;
        let group = c / 8;
        let mut bit = 0;
        if group > 0 {
            bit = p.u32(Superblocks, samples + 4 * (group - 1)) as usize;
            p.items.directory += 1;
        }
        let first = h.maxima + 4 * group;
        let widths = p.get(Superblocks, first..h.maxima + c / 2 + 1);
        p.items.directory += (c % 8 + 1) as u64;
        bit += (0..c % 8).map(|k| 32 * width(widths, k)).sum::<usize>();
        let w = width(widths, c % 8);
        p.items.impacts += 1;
        let payload = h.maxima + h.m.div_ceil(64);
        p.bits(Superblocks, 8 * payload + bit + rank % 32 * w, w) as u8
    }

    /// Appends the residuals of positions `lo..hi` of the current frame.
    fn residuals(
        &mut self,
        p: &mut Probe,
        h: BicHeader,
        lo: usize,
        hi: usize,
        out: &mut Vec<Posting>,
    ) {
        let f = self.frame.as_mut().unwrap();
        if f.headers.is_empty() {
            let at = h.headers + 4 * f.i;
            f.headers = p
                .get(Documents, at..at + f.docs.len().div_ceil(32))
                .to_vec();
            p.items.directory += f.headers.len() as u64;
        }
        for c in lo / 32..=(hi - 1) / 32 {
            let docs = &f.docs[32 * c..f.docs.len().min(32 * c + 32)];
            let list = f.residuals[c].get_or_insert_with(|| {
                let before: usize = f.headers[..c].iter().map(|&h| patched_bits(h)).sum();
                let bit = 8 * h.payload + f.value_bit + before;
                let end = bit + chunk_bits(f.headers[c], docs.len());
                let mut r = Reader::new(p.get(Documents, bit / 8..end.div_ceil(8)));
                if end > bit {
                    r.read(bit % 8);
                }
                p.items.impacts += docs.len() as u64;
                let mut list = Vec::with_capacity(32);
                unpack(&mut r, f.headers[c], docs, &mut list);
                list
            });
            let (a, b) = (lo.max(32 * c), hi.min(32 * c + 32));
            out.extend_from_slice(&list[a - 32 * c..b - 32 * c]);
        }
    }
}

impl Cursor for BicCursor {
    fn read(&mut self, p: &mut Probe, j: u32, out: &mut Vec<Posting>) {
        if p.len(Superblocks) == 0 {
            return; // a term without postings
        }
        let h = match self.header {
            Some(h) => h,
            None => *self.header.insert(self.load_header(p)),
        };
        let (start, end) = self.g.span(j);
        let (frames, dir) = Self::frames(p, h.n);
        let hit = |f: &Frame| f.lo <= start && start <= *f.docs.last().unwrap();
        if !self.frame.as_ref().is_some_and(hit) {
            // First frame whose last document is at or after `start`.
            let (mut lo, mut hi) = (0, frames);
            while lo < hi {
                let mid = (lo + hi) / 2;
                p.items.directory += 1;
                if p.u32(Documents, dir + 16 * mid) < start {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            if lo == frames {
                return;
            }
            self.frame = Some(Self::load_frame(p, h, lo));
        }
        let mut max = None;
        loop {
            let f = self.frame.as_ref().unwrap();
            let lo = f.docs.partition_point(|&d| d < start);
            let hi = f.docs.partition_point(|&d| d < end);
            let (i, last) = (f.i, *f.docs.last().unwrap());
            if lo < hi {
                let max = *max.get_or_insert_with(|| {
                    let sb = self.g.sb;
                    let steps = f.docs[..=lo].windows(2);
                    let new = steps.filter(|w| w[0] / sb != w[1] / sb).count();
                    Self::maximum(p, h, f.rank as usize + new)
                });
                let from = out.len();
                self.residuals(p, h, lo, hi, out);
                for x in &mut out[from..] {
                    x.1 = max - x.1;
                }
            }
            // The superblock may go on in the next frame.
            if last + 1 >= end || i + 1 == frames {
                return;
            }
            self.frame = Some(Self::load_frame(p, h, i + 1));
        }
    }
    fn forget(&mut self) {
        self.header = None;
        self.frame = None;
    }
}

impl Layout for Bic {
    fn format(&self) -> &'static dyn Bs1Format {
        if self.nested {
            &formats::bic_pfor32_sbp_res_dir::BicPfor32SbpResDir
        } else {
            &formats::bic_pfor32_sbd_res_dir::BicPfor32SbdResDir
        }
    }
    fn maxima_read(&self) -> MaximaRead {
        if self.nested {
            MaximaRead::SuperblockLevel
        } else {
            MaximaRead::FullDecode
        }
    }
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
        if p.len(Superblocks) == 0 {
            return Vec::new();
        }
        let (occupied, at, end) = if self.nested {
            let inner = p.u32(Superblocks, 0) as usize;
            let (numbers, _) = bic_positions(p, Superblocks, 4 + inner);
            (numbers, 4, 4 + inner)
        } else {
            // Which superblocks are occupied is only implied by the document positions.
            let (mut docs, _) = bic_positions(p, Documents, 0);
            docs.iter_mut().for_each(|d| *d /= g.sb);
            docs.dedup();
            (docs, 0, p.len(Superblocks))
        };
        // The sampled offsets and the count at the end are not needed for a full read.
        let maxima = p.get(Superblocks, at..end - 4 * occupied.len().div_ceil(256));
        p.items.impacts += occupied.len() as u64;
        p.items.directory += occupied.len().div_ceil(32) as u64;
        formats::pef_vpack32::read_values(&occupied, maxima)
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        Box::new(BicCursor {
            g,
            nested: self.nested,
            header: None,
            frame: None,
        })
    }
}
