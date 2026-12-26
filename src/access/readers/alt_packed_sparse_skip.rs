//! Readers of `alt_packed_sparse_skip`: dense stretches and chunks of 32 packed postings, both
//! found by binary search.
//!
//! Reading one superblock:
//! 1. find its region in the table (the last region is kept);
//! 2. search the stretch headers for the last stretch that starts at or before the superblock,
//!    and add the overlap of that one and of the later ones that start inside;
//! 3. the headers also say which sparse postings can lie in the superblock, so only the
//!    entries of those chunks are searched. Decode chunks until one starts after the
//!    superblock (the last chunk is kept).

use crate::access::probe::{Level, Probe};
use crate::access::timed::{PAD, Scores, Stored, Tally, Timed, bump, load};
use crate::access::{Cursor, Geometry, Layout};
use crate::bs1::formats::alt_packed_sparse_skip::{
    AltPackedSparseSkip, CHUNK, CHUNK_ENTRY, ChunkEntry, Region, STRETCH, TABLE_ENTRY, body_offset,
    half, partition,
};
use crate::bs1::{Bs1Format, Posting};
use Level::{Documents, Superblocks};

pub struct Reader;

/// Slots of a region.
const SLOTS: u32 = 1 << 16;

// ---------------- the counting reader ----------------

fn read_half(p: &mut Probe, level: Level, at: usize) -> usize {
    half(p.get(level, at..at + 2), 0)
}

/// A u16 looked at by a search or a walk through a directory.
fn look(p: &mut Probe, at: usize) -> usize {
    p.items.directory += 1;
    read_half(p, Documents, at)
}

fn chunk_entry(p: &mut Probe, level: Level, at: usize) -> ChunkEntry {
    p.items.directory += 1;
    ChunkEntry::parse(p.get(level, at..at + CHUNK_ENTRY))
}

/// Region number `i` of the table, which has `count` entries, and the start of its dense bytes.
fn region(p: &mut Probe, level: Level, i: usize, count: usize) -> (Region, usize) {
    let at = 2 + TABLE_ENTRY * i;
    p.items.directory += 1;
    let end = if i + 1 < count {
        p.u32(level, at + TABLE_ENTRY + 2) as usize
    } else {
        p.len(level)
    };
    let r = Region::new(p.get(level, at..at + TABLE_ENTRY), end);
    let dense = r.dense(|at| chunk_entry(p, level, at));
    (r, dense)
}

/// Appends chunk `c` of region `r` as (slot, value), and counts it.
fn chunk(p: &mut Probe, level: Level, r: &Region, c: usize, out: &mut Vec<(u16, u8)>) {
    let e = chunk_entry(p, level, r.entries + CHUNK_ENTRY * c);
    let (len, at) = (r.chunk_len(c), r.chunks + e.start);
    p.items.positions += len as u64;
    p.items.impacts += len as u64;
    e.unpack(p.get(level, at..at + e.bytes(len)), len, out);
}

/// Appends the nonzero ones of the dense bytes at `at`; the first belongs to id `first`.
fn dense_bytes(
    p: &mut Probe,
    level: Level,
    at: usize,
    len: usize,
    first: u32,
    out: &mut Vec<Posting>,
) {
    p.items.impacts += len as u64;
    let bytes = p.get(level, at..at + len).iter();
    out.extend((first..).zip(bytes.copied()).filter(|x| x.1 != 0));
}

struct SkipCursor {
    g: Geometry,
    /// Region number, and the region with the start of its dense bytes if the term has it.
    region: Option<(u32, Option<(Region, usize)>)>,
    /// The chunk of that region held in `postings`.
    chunk: Option<usize>,
    postings: Vec<(u16, u8)>,
}

impl SkipCursor {
    fn enter(&mut self, p: &mut Probe, number: u32) -> Option<(Region, usize)> {
        if let Some((n, r)) = self.region
            && n == number
        {
            return r;
        }
        self.chunk = None;
        let mut found = None;
        if p.len(Documents) > 0 {
            let count = read_half(p, Documents, 0);
            let number = number as usize;
            let i = partition(0, count, |i| look(p, 2 + TABLE_ENTRY * i) < number);
            if i < count && look(p, 2 + TABLE_ENTRY * i) == number {
                found = Some(region(p, Documents, i, count));
            }
        }
        self.region = Some((number, found));
        found
    }
}

impl Cursor for SkipCursor {
    fn read(&mut self, p: &mut Probe, j: u32, out: &mut Vec<Posting>) {
        let (start, _) = self.g.span(j);
        let Some((r, dense)) = self.enter(p, start / SLOTS) else {
            return;
        };
        let origin = start / SLOTS * SLOTS;
        let start = (start % SLOTS) as usize;
        let end = start + self.g.sb as usize;
        let from = out.len();

        let header = |i: usize| r.headers + STRETCH * i;
        let after = partition(0, r.stretches, |i| look(p, header(i) + 2) <= start);
        let mut i = after.saturating_sub(1);
        // The sparse postings that can lie in the superblock are numbers lo..hi.
        let (mut lo, mut hi) = (0, r.sparse);
        if after > 0 {
            lo = look(p, header(i));
        }
        while i < r.stretches {
            let first = look(p, header(i) + 2);
            if first >= end {
                hi = look(p, header(i));
                break;
            }
            let before = look(p, header(i) + 4);
            let next = if i + 1 < r.stretches {
                look(p, header(i + 1) + 4)
            } else {
                r.end - dense
            };
            let stop = first + next - before;
            let (a, z) = (first.max(start), stop.min(end));
            if a < z {
                let at = dense + before + a - first;
                dense_bytes(p, Documents, at, z - a, origin + a as u32, out);
            }
            if stop >= end {
                hi = look(p, header(i));
                break;
            }
            i += 1;
        }

        if lo < hi {
            let last = (hi - 1) / CHUNK;
            let entry = |c: usize| r.entries + CHUNK_ENTRY * c;
            // The last chunk that starts at or before the superblock, or the first possible one.
            let mut c = partition(lo / CHUNK + 1, last + 1, |c| look(p, entry(c)) <= start) - 1;
            while c <= last && look(p, entry(c)) < end {
                if self.chunk != Some(c) {
                    self.chunk = Some(c);
                    self.postings.clear();
                    chunk(p, Documents, &r, c, &mut self.postings);
                }
                for &(slot, value) in &self.postings {
                    if (start..end).contains(&usize::from(slot)) {
                        out.push((origin + u32::from(slot), value));
                    }
                }
                c += 1;
            }
        }
        out[from..].sort_unstable();
    }
    fn forget(&mut self) {
        self.region = None;
        self.chunk = None;
    }
}

impl Layout for Reader {
    fn format(&self) -> &'static dyn Bs1Format {
        &AltPackedSparseSkip
    }
    fn read_maxima(&self, _: Geometry, p: &mut Probe) -> Vec<Posting> {
        let mut out = Vec::new();
        if p.len(Superblocks) == 0 {
            return out;
        }
        let count = read_half(p, Superblocks, 0);
        let mut pairs = Vec::new();
        for i in 0..count {
            let origin = (read_half(p, Superblocks, 2 + TABLE_ENTRY * i) as u32) * SLOTS;
            let (r, dense) = region(p, Superblocks, i, count);
            pairs.clear();
            for c in 0..r.chunk_count() {
                chunk(p, Superblocks, &r, c, &mut pairs);
            }
            out.extend(pairs.iter().map(|&(s, v)| (origin + u32::from(s), v)));
            let headers = p.get(Superblocks, r.headers..r.entries);
            let headers = headers.as_chunks::<STRETCH>().0;
            p.items.directory += headers.len() as u64;
            for (k, h) in headers.iter().enumerate() {
                let next = headers.get(k + 1).map_or(r.end - dense, |n| half(n, 4));
                let (first, before) = (origin + half(h, 2) as u32, half(h, 4));
                let len = next - before;
                dense_bytes(p, Superblocks, dense + before, len, first, &mut out);
            }
        }
        // Search needs no order; the check of the answer does.
        out.sort_unstable();
        out
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        Box::new(SkipCursor {
            g,
            region: None,
            chunk: None,
            postings: Vec::new(),
        })
    }
}

// ---------------- the timed reader: the same steps without logging ----------------

/// A decoded chunk. Only the first `len` items mean something; the slots after them are
/// `u16::MAX` up to number 32.
struct Unpacked {
    bmi2: bool,
    len: usize,
    /// The first posting, then 8 groups of 4.
    slots: [u16; CHUNK + 1],
    values: [u8; CHUNK],
}

/// The 64 bits from bit `bit`. Reads 16 bytes from a byte of the chunk, so [`PAD`] covers them.
#[inline(always)]
fn window(b: &[u8], bit: usize) -> u64 {
    let (at, shift) = (bit / 8, bit % 8);
    // Two shifts, because a shift by 64 is not allowed.
    load(b, at) >> shift | load(b, at + 8) << 1 << (63 - shift)
}

/// Moves consecutive fields of `width` bits to lanes of `lane` bits.
#[inline(always)]
fn spread(x: u64, width: usize, lane: usize) -> u64 {
    let mask = (1 << width) - 1;
    (0..64 / lane).fold(0, |y, i| y | (x >> (i * width) & mask) << (i * lane))
}

/// Decodes the chunk whose bits start at byte `at`. `spread` is the function above or the
/// same thing in one instruction.
#[inline(always)]
fn unpack(
    b: &[u8],
    at: usize,
    e: &ChunkEntry,
    len: usize,
    slots: &mut [u16; CHUNK + 1],
    values: &mut [u8; CHUNK],
    spread: impl Fn(u64, usize, usize) -> u64,
) {
    /// 1 in each of the 4 lanes.
    const ONES: u64 = 0x0001_0001_0001_0001;
    slots[0] = e.first as u16;
    let mut base = e.first as u64;
    let gaps = len - 1;
    let groups = slots[1..].as_chunks_mut::<4>().0;
    for (i, group) in groups.iter_mut().enumerate().take(gaps.div_ceil(4)) {
        let steps = spread(window(b, 8 * at + 4 * i * e.gap_bits), e.gap_bits, 16);
        // Lane k of the product is the sum of lanes 0..=k. Slots are below 65,536, so nothing
        // is carried out of a valid lane; what follows the last posting only disturbs lanes
        // above it.
        let sums = steps.wrapping_add(ONES).wrapping_mul(ONES);
        let sums = sums.wrapping_add(base.wrapping_mul(ONES));
        for (k, slot) in group.iter_mut().enumerate() {
            *slot = (sums >> (16 * k)) as u16;
        }
        base = sums >> 48;
    }
    let start = 8 * at + gaps * e.gap_bits;
    let groups = values.as_chunks_mut::<8>().0;
    for (i, group) in groups.iter_mut().enumerate().take(len.div_ceil(8)) {
        let bits = window(b, start + 8 * i * e.value_bits);
        *group = spread(bits, e.value_bits, 8).to_le_bytes();
    }
    slots[len..].fill(u16::MAX);
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "bmi2")]
fn unpack_bmi2(
    b: &[u8],
    at: usize,
    e: &ChunkEntry,
    len: usize,
    slots: &mut [u16; CHUNK + 1],
    values: &mut [u8; CHUNK],
) {
    let one_instruction = |x, width: usize, lane: usize| {
        // The lowest bit of every lane, times `width` ones.
        let lowest = if lane == 8 {
            u64::MAX / 255
        } else {
            u64::MAX / 65_535
        };
        std::arch::x86_64::_pdep_u64(x, lowest * ((1 << width) - 1))
    };
    unpack(b, at, e, len, slots, values, one_instruction);
}

impl Unpacked {
    fn new() -> Self {
        Self {
            #[cfg(target_arch = "x86_64")]
            bmi2: is_x86_feature_detected!("bmi2"),
            #[cfg(not(target_arch = "x86_64"))]
            bmi2: false,
            len: 0,
            slots: [u16::MAX; CHUNK + 1],
            values: [0; CHUNK],
        }
    }

    /// Decodes chunk `c` of region `r`.
    #[inline(always)]
    fn fill<const C: bool>(&mut self, b: &[u8], r: &Region, c: usize, n: &mut Tally) {
        let entry = r.entries + CHUNK_ENTRY * c;
        let e = ChunkEntry::parse(&b[entry..entry + CHUNK_ENTRY]);
        let at = r.chunks + e.start;
        self.len = r.chunk_len(c);
        if C {
            n.positions += self.len as u64;
            n.impacts += self.len as u64;
        }
        let (slots, values) = (&mut self.slots, &mut self.values);
        #[cfg(target_arch = "x86_64")]
        if self.bmi2 {
            // SAFETY: `bmi2` is true only if the CPU has the feature.
            return unsafe { unpack_bmi2(b, at, &e, self.len, slots, values) };
        }
        unpack(b, at, &e, self.len, slots, values, spread);
    }
}

/// Region number `i` of a table with `count` entries, and the start of its dense bytes.
#[inline(always)]
fn timed_region(b: &[u8], i: usize, count: usize) -> (Region, usize) {
    let at = 2 + TABLE_ENTRY * i;
    let end = if i + 1 < count {
        body_offset(&b[at + TABLE_ENTRY..])
    } else {
        b.len() - PAD
    };
    let r = Region::new(&b[at..at + TABLE_ENTRY], end);
    let dense = r.dense(|at| ChunkEntry::parse(&b[at..at + CHUNK_ENTRY]));
    (r, dense)
}

#[inline(always)]
fn add_bytes(out: &mut [u16], values: &[u8], w: u16) {
    for (o, &v) in out.iter_mut().zip(values) {
        bump(o, w, u16::from(v));
    }
}

pub struct State {
    /// Number of the region the next fields describe.
    number: u32,
    /// Without stretches and sparse postings if the term does not have the region.
    region: Region,
    dense: usize,
    /// The chunk of that region held in `unpacked`, or `usize::MAX`.
    chunk: usize,
    unpacked: Unpacked,
}

impl State {
    fn enter(&mut self, b: &[u8], number: u32) {
        self.number = number;
        self.region = Region::default();
        self.chunk = usize::MAX;
        if b.len() == PAD {
            return;
        }
        let count = half(b, 0);
        let number = number as usize;
        let i = partition(0, count, |i| half(b, 2 + TABLE_ENTRY * i) < number);
        if i < count && half(b, 2 + TABLE_ENTRY * i) == number {
            (self.region, self.dense) = timed_region(b, i, count);
        }
    }
}

impl Timed for Reader {
    type State = State;
    const NAME: &'static str = "alt_packed_sparse_skip";
    fn state(_: Geometry) -> State {
        State {
            number: u32::MAX,
            region: Region::default(),
            dense: 0,
            chunk: usize::MAX,
            unpacked: Unpacked::new(),
        }
    }
    fn reset(s: &mut State) {
        s.number = u32::MAX;
        s.chunk = usize::MAX;
    }
    fn maxima<const C: bool>(
        t: &Stored,
        _: Geometry,
        s: &mut State,
        w: u16,
        ub: &mut [u16],
        n: &mut Tally,
    ) {
        let b = &t.sbs[..];
        if b.len() == PAD {
            return;
        }
        // The kept chunk is overwritten.
        s.chunk = usize::MAX;
        let count = half(b, 0);
        for i in 0..count {
            let out = &mut ub[half(b, 2 + TABLE_ENTRY * i) * SLOTS as usize..];
            let (r, dense) = timed_region(b, i, count);
            for c in 0..r.chunk_count() {
                let u = &mut s.unpacked;
                u.fill::<C>(b, &r, c, n);
                for (&slot, &v) in u.slots[..u.len].iter().zip(&u.values) {
                    bump(&mut out[usize::from(slot)], w, u16::from(v));
                }
            }
            let headers = b[r.headers..r.entries].as_chunks::<STRETCH>().0;
            for (k, h) in headers.iter().enumerate() {
                let next = headers.get(k + 1).map_or(r.end - dense, |x| half(x, 4));
                let bytes = &b[dense + half(h, 4)..dense + next];
                add_bytes(&mut out[half(h, 2)..], bytes, w);
                if C {
                    n.impacts += bytes.len() as u64;
                }
            }
        }
    }
    #[inline]
    fn read<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut State,
        j: u32,
        w: u16,
        acc: &mut Scores,
        n: &mut Tally,
    ) {
        let b = &t.docs[..];
        let start = j * g.sb;
        if s.number != start / SLOTS {
            s.enter(b, start / SLOTS);
        }
        let (r, dense) = (s.region, s.dense);
        let start = (start % SLOTS) as usize;
        let end = start + g.sb as usize;

        let header = |i: usize| r.headers + STRETCH * i;
        let after = partition(0, r.stretches, |i| half(b, header(i) + 2) <= start);
        let mut i = after.saturating_sub(1);
        // The sparse postings that can lie in the superblock are numbers lo..hi.
        let (mut lo, mut hi) = (0, r.sparse);
        if after > 0 {
            lo = half(b, header(i));
        }
        while i < r.stretches {
            let first = half(b, header(i) + 2);
            if first >= end {
                hi = half(b, header(i));
                break;
            }
            let before = half(b, header(i) + 4);
            let next = if i + 1 < r.stretches {
                half(b, header(i + 1) + 4)
            } else {
                r.end - dense
            };
            let stop = first + next - before;
            let (a, z) = (first.max(start), stop.min(end));
            if a < z {
                let at = dense + before + a - first;
                add_bytes(&mut acc[a - start..z - start], &b[at..at + z - a], w);
                if C {
                    n.impacts += (z - a) as u64;
                }
            }
            if stop >= end {
                hi = half(b, header(i));
                break;
            }
            i += 1;
        }
        if lo >= hi {
            return;
        }

        let last = (hi - 1) / CHUNK;
        let entry = |c: usize| r.entries + CHUNK_ENTRY * c;
        // The last chunk that starts at or before the superblock, or the first possible one.
        let mut c = partition(lo / CHUNK + 1, last + 1, |c| half(b, entry(c)) <= start) - 1;
        while c <= last && half(b, entry(c)) < end {
            if s.chunk != c {
                s.chunk = c;
                s.unpacked.fill::<C>(b, &r, c, n);
            }
            let u = &s.unpacked;
            // Slots are sorted, so counting the smaller ones finds the first one inside. The
            // filler slots are never smaller.
            let below = u.slots[..CHUNK].iter();
            let below: u16 = below.map(|&x| u16::from(x < start as u16)).sum();
            for i in usize::from(below)..u.len {
                let d = usize::from(u.slots[i]) - start;
                if d >= g.sb as usize {
                    break;
                }
                bump(&mut acc[d % 128], w, u16::from(u.values[i % CHUNK]));
            }
            c += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::timed::replay;
    use crate::access::{Occupied, Term};
    use crate::bs1::formats::alt_packed_sparse_skip::tests::edge_lists;
    use crate::bs1::superblock_maxima;

    #[test]
    fn costs_by_hand() {
        let g = Geometry { docs: 1024, sb: 64 };
        let list = [(5, 3), (70, 9), (600, 200)];
        let index = Occupied::new(g, &list);
        let mut t = Term::new(g, &Reader, &list, &index);
        // Region count, table entry, chunk entry; 2 gaps of 3 bits and 3 values of 8 bits.
        let m = t.maxima();
        assert_eq!((m.bytes, m.regions), (2 + 10 + 5 + 4, 1));
        assert_eq!((m.items.positions, m.items.impacts), (3, 3));
        // The same with gaps of 10 bits. The chunk is decoded once for the three reads.
        let c = t.query(&[0, 1, 9]).cursor;
        assert_eq!((c.bytes, c.regions), (2 + 10 + 5 + 6, 1));
        assert_eq!((c.items.positions, c.items.impacts), (3, 3));
    }

    #[test]
    fn a_dense_superblock_decodes_no_chunk() {
        // 40 sparse postings, a stretch over superblocks 100..110, one more sparse posting.
        let mut list: Vec<Posting> = (0..40).map(|i| (100 * i, 5)).collect();
        list.extend((6400..7040).map(|d| (d, 6)));
        list.push((9000, 7));
        let g = Geometry { docs: 9999, sb: 64 };
        let index = Occupied::new(g, &list);
        let mut t = Term::new(g, &Reader, &list, &index);
        let c = t.query(&[100, 105, 109]).cursor;
        assert_eq!((c.items.positions, c.items.impacts), (0, 3 * 64));
        // The first posting's superblock decodes the first chunk only.
        assert_eq!(t.query(&[0]).cursor.items.positions, 32);
    }

    #[test]
    fn both_unpackers_equal_the_plain_decoder() {
        // Every pair of widths and every length, with pseudo-random bits.
        let mut x = 1u64;
        for gap_bits in 0..=16 {
            for value_bits in 1..=8 {
                for len in 1..=CHUNK {
                    let e = ChunkEntry {
                        first: 11,
                        gap_bits,
                        value_bits,
                        start: 0,
                    };
                    let mut b: Vec<u8> = (0..e.bytes(len))
                        .map(|_| {
                            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                            (x >> 56) as u8
                        })
                        .collect();
                    // Keep the slots below 65,536: clear the gaps, except one of all ones.
                    if gap_bits > 10 {
                        for bit in 0..(len - 1) * gap_bits {
                            let keep = bit / gap_bits == len / 2 && bit % gap_bits < 15;
                            b[bit / 8] &= !(1 << (bit % 8));
                            b[bit / 8] |= u8::from(keep) << (bit % 8);
                        }
                    }
                    let mut want = Vec::new();
                    e.unpack(&b, len, &mut want);
                    // Bytes after the chunk must not matter.
                    b.extend([0xff; PAD]);
                    let mut u = Unpacked::new();
                    let check = |u: &Unpacked| {
                        let got: Vec<_> = u.slots[..len].iter().copied().zip(u.values).collect();
                        assert_eq!(got, want, "{gap_bits} {value_bits} {len}");
                        assert!(u.slots[len..].iter().all(|&s| s == u16::MAX));
                    };
                    unpack(&b, 0, &e, len, &mut u.slots, &mut u.values, spread);
                    check(&u);
                    #[cfg(target_arch = "x86_64")]
                    if u.bmi2 {
                        u = Unpacked::new();
                        // SAFETY: the feature was detected.
                        unsafe { unpack_bmi2(&b, 0, &e, len, &mut u.slots, &mut u.values) };
                        check(&u);
                    }
                }
            }
        }
    }

    #[test]
    fn both_readers_on_edge_cases() {
        let (docs, lists) = edge_lists();
        for sb in [32, 64, 128] {
            let g = Geometry { docs, sb };
            let all: Vec<u32> = (0..g.superblocks() as u32).collect();
            for list in &lists {
                let index = Occupied::new(g, list);
                // `Term` panics if the counting reader gives a wrong answer.
                let mut t = Term::new(g, &Reader, list, &index);
                let (a, b) = (t.maxima().items, t.query(&all).with_empty.items);

                let stored = Stored::new(t.encoded());
                let mut ub = vec![0; g.superblocks()];
                let (mut tally, mut got) = (Tally::default(), Vec::new());
                replay::<Reader, true>(
                    g,
                    &[(&stored, 1)],
                    &all,
                    &mut [Reader::state(g)],
                    &mut ub,
                    &mut tally,
                    |acc| got.extend_from_slice(&acc[..sb as usize]),
                );
                let nonzero = |v: &[u16]| -> Vec<Posting> {
                    let all = v.iter().enumerate().map(|(i, &v)| (i as u32, v as u8));
                    all.filter(|x| x.1 != 0).collect()
                };
                assert_eq!(nonzero(&got), *list);
                assert_eq!(nonzero(&ub), superblock_maxima(list, sb));
                assert_eq!(tally.positions, a.positions + b.positions);
                assert_eq!(tally.impacts, a.impacts + b.impacts);
            }
        }
    }
}
