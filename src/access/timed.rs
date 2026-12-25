//! Readers without logging, for timing the same reads that [`super::readers`] counts.
//!
//! Each reader follows its counting twin step by step: the same searches, the same groups
//! decoded, the same last-group cache per term. `C = true` makes it tally the numbers it
//! decodes, and `tests/access_timed.rs` compares that tally with the twin's. `C = false`
//! compiles the tally away.
//!
//! What a read produces is what search uses: superblock maxima times the term's weight are
//! added to an array of bounds, document values times the weight to the scores of the
//! superblock's documents (saturating `u16`, as in `query/live_block.rs:119-153`). So a
//! dense layout is not charged for making a list, nor a sparse one for making zeros.

use std::hint::black_box;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::Geometry;
use crate::SimdBp256;
use crate::bs1::Encoded;
use crate::bs1::formats::bic_pfor32_sbd_dir::{patched_bits, width, word};
use crate::simdbp::Kernel;

const GROUP: usize = 256;
/// Zero bytes after each level, so that 8-byte loads near the end stay inside. Not part of
/// the format, and never decoded.
const PAD: usize = 16;

/// Numbers decoded (directory items are left out).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub positions: u64,
    pub impacts: u64,
}

/// One term's stored bytes. `Arc` only so that geometries can share a document level.
pub struct Stored {
    docs: Arc<[u8]>,
    sbs: Arc<[u8]>,
}

impl Stored {
    pub fn new(e: &Encoded) -> Self {
        let pad = |v: &[u8]| [v, &[0; PAD]].concat().into();
        Self {
            docs: pad(&e.blocks),
            sbs: pad(&e.superblocks),
        }
    }
    /// Shares `other`'s document level if the bytes are the same.
    pub fn share(&mut self, other: &Stored) {
        if self.docs == other.docs {
            self.docs = other.docs.clone();
        }
    }
    /// Bytes of both levels, padding left out.
    pub fn len(&self) -> usize {
        self.docs.len() + self.sbs.len() - 2 * PAD
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The scores of one superblock's documents.
pub type Scores = [u16; 128];

pub trait Timed {
    /// What one term keeps between reads within a query.
    type State;
    const NAME: &'static str;
    fn state(g: Geometry) -> Self::State;
    /// Forgets the last query's term.
    fn reset(s: &mut Self::State);
    /// Adds `w` times every superblock maximum of the term to `ub`.
    fn maxima<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut Self::State,
        w: u16,
        ub: &mut [u16],
        n: &mut Tally,
    );
    /// Adds `w` times the values of superblock `j` to `acc`. Calls come in increasing `j`.
    fn read<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut Self::State,
        j: u32,
        w: u16,
        acc: &mut Scores,
        n: &mut Tally,
    );
}

/// Replays one query: every superblock maximum of each term, then each selected superblock
/// for every term, in the order of Parker's loop (superblocks ascending, terms inside).
/// `ub` must be zero. Returns the times of the two parts.
pub fn replay<L: Timed, const C: bool>(
    g: Geometry,
    terms: &[(&Stored, u16)],
    selected: &[u32],
    states: &mut [L::State],
    ub: &mut [u16],
    n: &mut Tally,
    mut sink: impl FnMut(&Scores),
) -> (Duration, Duration) {
    let states = &mut states[..terms.len()];
    let t0 = Instant::now();
    for (&(t, w), s) in terms.iter().zip(states.iter_mut()) {
        L::reset(s);
        L::maxima::<C>(t, g, s, w, ub, n);
    }
    black_box(&mut *ub);
    let t1 = Instant::now();
    for &j in selected {
        let mut acc = [0; 128];
        for (&(t, w), s) in terms.iter().zip(states.iter_mut()) {
            L::read::<C>(t, g, s, j, w, &mut acc, n);
        }
        sink(black_box(&acc));
    }
    (t1 - t0, t1.elapsed())
}

// ---------------------------------------------------------------- shared helpers

/// 8 little-endian bytes from `at`. `at` lies in the level, so [`PAD`] covers the rest.
#[inline(always)]
fn load(b: &[u8], at: usize) -> u64 {
    debug_assert!(at + 8 <= b.len());
    // SAFETY: every caller's `at` comes from the format's own offsets and is at most the
    // level's length; `Stored` appends 16 bytes. Checked in debug builds.
    u64::from_le(unsafe { b.as_ptr().add(at).cast::<u64>().read_unaligned() })
}

/// `width` (at most 56) bits from bit `bit`.
#[inline(always)]
fn bits(b: &[u8], bit: usize, width: usize) -> u64 {
    (load(b, bit / 8) >> (bit % 8)) & ((1 << width) - 1)
}

#[inline(always)]
fn bump(slot: &mut u16, w: u16, v: u16) {
    *slot = slot.saturating_add(v.wrapping_mul(w));
}

#[inline(always)]
fn add_dense(out: &mut [u16], values: &[u16], w: u16) {
    for (o, &v) in out.iter_mut().zip(values) {
        bump(o, w, v);
    }
}

/// Little-endian words in place; the stored offsets are even and `Arc<[u8]>` starts aligned.
#[inline(always)]
fn as_words(b: &[u8]) -> &[u16] {
    // SAFETY: every bit pattern is a valid u16.
    let (head, words, _) = unsafe { b.align_to::<u16>() };
    assert!(head.is_empty() && cfg!(target_endian = "little"));
    words
}

#[inline(always)]
fn varint(b: &[u8], at: &mut usize) -> u32 {
    let (mut x, mut shift) = (0, 0);
    loop {
        let c = b[*at];
        *at += 1;
        x |= u32::from(c & 127) << shift;
        if c < 128 {
            return x;
        }
        shift += 7;
    }
}

/// Offset of set bit number `k` (from 0) of `x`.
#[inline(always)]
fn select_bit(mut x: u64, k: usize) -> usize {
    #[cfg(all(target_arch = "x86_64", target_feature = "bmi2"))]
    {
        // SAFETY: compiled only when the build targets BMI2.
        x = unsafe { std::arch::x86_64::_pdep_u64(1 << k, x) };
    }
    #[cfg(not(all(target_arch = "x86_64", target_feature = "bmi2")))]
    for _ in 0..k {
        x &= x - 1;
    }
    x.trailing_zeros() as usize
}

// ---------------------------------------------------------------- dense SIMDBP

pub struct Simdbp;

struct Row {
    n: usize,
    kernel: Kernel,
    widths: Vec<u16>,
    offsets: Vec<u32>,
    ready: bool,
    group: usize,
    values: [u16; GROUP],
}

impl Row {
    fn new(n: usize) -> Self {
        let groups = n.div_ceil(GROUP);
        Self {
            n,
            kernel: Kernel::best(16),
            widths: vec![0; groups.next_multiple_of(GROUP)],
            offsets: vec![0; groups],
            ready: false,
            group: usize::MAX,
            values: [0; GROUP],
        }
    }
    fn reset(&mut self) {
        self.ready = false;
        self.group = usize::MAX;
    }
    #[inline]
    fn load<const C: bool>(&mut self, bytes: &[u8], g: usize, n: &mut Tally) {
        if !self.ready {
            self.ready = true;
            let start = SimdBp256::headers_len(self.n);
            let headers = as_words(&bytes[..start])
                .as_chunks::<{ SimdBp256::HEADER_BYTES / 2 }>()
                .0;
            for (h, w) in headers.iter().zip(self.widths.as_chunks_mut::<GROUP>().0) {
                self.kernel.unpack(16, 4, h, w);
            }
            let mut at = start;
            for (o, &w) in self.offsets.iter_mut().zip(&self.widths) {
                *o = at as u32;
                at += SimdBp256::group_data_bytes(usize::from(w));
            }
        }
        if self.group == g {
            return;
        }
        self.group = g;
        if C {
            n.impacts += GROUP.min(self.n - g * GROUP) as u64;
        }
        let w = usize::from(self.widths[g]);
        if w == 0 {
            self.values.fill(0);
        } else {
            let at = self.offsets[g] as usize;
            let data = &bytes[at..at + SimdBp256::group_data_bytes(w)];
            self.kernel.unpack(16, w, as_words(data), &mut self.values);
        }
    }
}

pub struct SimdbpState {
    docs: Row,
    sbs: Row,
}

impl Timed for Simdbp {
    type State = SimdbpState;
    const NAME: &'static str = "simdbp";
    fn state(g: Geometry) -> SimdbpState {
        SimdbpState {
            docs: Row::new(g.docs as usize),
            sbs: Row::new(g.superblocks()),
        }
    }
    fn reset(s: &mut SimdbpState) {
        s.docs.reset();
        s.sbs.reset();
    }
    fn maxima<const C: bool>(
        t: &Stored,
        _: Geometry,
        s: &mut SimdbpState,
        w: u16,
        ub: &mut [u16],
        n: &mut Tally,
    ) {
        for (i, out) in ub.chunks_mut(GROUP).enumerate() {
            s.sbs.load::<C>(&t.sbs, i, n);
            add_dense(out, &s.sbs.values, w);
        }
    }
    #[inline]
    fn read<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut SimdbpState,
        j: u32,
        w: u16,
        acc: &mut Scores,
        n: &mut Tally,
    ) {
        let start = (j * g.sb) as usize;
        s.docs.load::<C>(&t.docs, start / GROUP, n);
        let sb = g.sb as usize;
        add_dense(&mut acc[..sb], &s.docs.values[start % GROUP..][..sb], w);
    }
}

// ---------------------------------------------------------------- t56_fdir

pub struct T56Fdir;

pub struct T56State {
    kernel: Kernel,
    group: usize,
    empty: bool,
    values: [u16; GROUP],
}

const T56_HEADER: usize = 16;
const RECORD: usize = 100;

/// Kind byte and payload start of group `i`; a level has `groups` groups.
#[inline(always)]
fn t56_find(b: &[u8], groups: usize, i: usize) -> (usize, usize) {
    let r = T56_HEADER + RECORD * (i / 32);
    let slot = i % 32;
    let offset = u16::from_le_bytes([b[r + 36 + 2 * slot], b[r + 37 + 2 * slot]]);
    let payload = T56_HEADER + RECORD * groups.div_ceil(32);
    (
        usize::from(b[r + 4 + slot]),
        payload + 2 * (word(b, r) as usize + usize::from(offset)),
    )
}

impl Timed for T56Fdir {
    type State = T56State;
    const NAME: &'static str = "t56_fdir";
    fn state(_: Geometry) -> T56State {
        T56State {
            kernel: Kernel::best(16),
            group: usize::MAX,
            empty: true,
            values: [0; GROUP],
        }
    }
    fn reset(s: &mut T56State) {
        s.group = usize::MAX;
    }
    fn maxima<const C: bool>(
        t: &Stored,
        _: Geometry,
        s: &mut T56State,
        w: u16,
        ub: &mut [u16],
        n: &mut Tally,
    ) {
        let groups = ub.len().div_ceil(GROUP);
        for (i, out) in ub.chunks_mut(GROUP).enumerate() {
            let (kind, at) = t56_find(&t.sbs, groups, i);
            if kind > 8 {
                for &[p, v] in t.sbs[at..at + 2 * (kind - 8)].as_chunks::<2>().0 {
                    bump(&mut out[usize::from(p)], w, u16::from(v));
                }
                if C {
                    n.positions += kind as u64 - 8;
                    n.impacts += kind as u64 - 8;
                }
            } else if kind > 0 {
                let data = as_words(&t.sbs[at..at + 32 * kind]);
                s.kernel.unpack(16, kind, data, &mut s.values);
                add_dense(out, &s.values, w);
                if C {
                    n.impacts += GROUP as u64;
                }
            }
        }
    }
    #[inline]
    fn read<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut T56State,
        j: u32,
        w: u16,
        acc: &mut Scores,
        n: &mut Tally,
    ) {
        let start = (j * g.sb) as usize;
        let i = start / GROUP;
        if s.group != i {
            s.group = i;
            let (kind, at) = t56_find(&t.docs, (g.docs as usize).div_ceil(GROUP), i);
            s.empty = kind == 0;
            if kind > 8 {
                s.values.fill(0);
                for &[p, v] in t.docs[at..at + 2 * (kind - 8)].as_chunks::<2>().0 {
                    s.values[usize::from(p)] = u16::from(v);
                }
                if C {
                    n.positions += kind as u64 - 8;
                    n.impacts += kind as u64 - 8;
                }
            } else if kind > 0 {
                let data = as_words(&t.docs[at..at + 32 * kind]);
                s.kernel.unpack(16, kind, data, &mut s.values);
                if C {
                    n.impacts += GROUP as u64;
                }
            }
        }
        if !s.empty {
            let sb = g.sb as usize;
            add_dense(&mut acc[..sb], &s.values[start % GROUP..][..sb], w);
        }
    }
}

// ---------------------------------------------------------------- sb_containers

pub struct SbContainers;

pub struct ChunkState {
    entries: usize,
    /// Chunk number the fields below describe, and whether the term has it.
    number: u32,
    present: bool,
    occupied: [u64; 4],
    ranks: [u16; 4],
    /// Start of each container and of its values, by rank.
    containers: [u32; 257],
    values: [u32; 257],
}

const ENTRY: usize = 11;

impl ChunkState {
    fn load(&mut self, t: &Stored, number: u32, sb: usize) {
        self.number = number;
        self.present = false;
        let b = &t.sbs;
        if self.entries == usize::MAX {
            self.entries = usize::from(u16::from_le_bytes([b[0], b[1]]));
        }
        let (mut lo, mut hi) = (0, self.entries);
        let at = loop {
            if lo == hi {
                return;
            }
            let mid = (lo + hi) / 2;
            let at = 2 + ENTRY * mid;
            match u32::from(u16::from_le_bytes([b[at], b[at + 1]])).cmp(&number) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => break at,
            }
        };
        self.present = true;
        let n = usize::from(b[at + 2]) + 1;
        let body = word(b, at + 3) as usize;
        let maxima = body + n.min(32);
        self.occupied = [0; 4];
        if n < 32 {
            for &l in &b[body..body + n] {
                self.occupied[usize::from(l) / 64] |= 1 << (l % 64);
            }
        } else {
            for (i, o) in self.occupied.iter_mut().enumerate() {
                *o = load(b, body + 8 * i);
            }
        }
        for i in 1..4 {
            self.ranks[i] = self.ranks[i - 1] + self.occupied[i - 1].count_ones() as u16;
        }
        let mut container = word(b, at + 7);
        let mut value = 0;
        for (i, &c) in b[maxima + n..maxima + 2 * n].iter().enumerate() {
            self.containers[i] = container;
            self.values[i] = value;
            let k = u32::from(c) + 1;
            container += k.min(sb as u32 / 8);
            value += k;
        }
        // The values start where the containers end.
        for v in &mut self.values[..n] {
            *v += container;
        }
        self.values[n] = value + container;
    }
}

impl Timed for SbContainers {
    type State = ChunkState;
    const NAME: &'static str = "sb_containers";
    fn state(_: Geometry) -> ChunkState {
        ChunkState {
            entries: usize::MAX,
            number: u32::MAX,
            present: false,
            occupied: [0; 4],
            ranks: [0; 4],
            containers: [0; 257],
            values: [0; 257],
        }
    }
    fn reset(s: &mut ChunkState) {
        s.entries = usize::MAX;
        s.number = u32::MAX;
    }
    fn maxima<const C: bool>(
        t: &Stored,
        _: Geometry,
        _: &mut ChunkState,
        w: u16,
        ub: &mut [u16],
        tally: &mut Tally,
    ) {
        let b = &t.sbs[..];
        if b.len() == PAD {
            return;
        }
        let entries = usize::from(u16::from_le_bytes([b[0], b[1]]));
        for e in b[2..2 + ENTRY * entries].as_chunks::<ENTRY>().0 {
            let first = 256 * usize::from(u16::from_le_bytes([e[0], e[1]]));
            let n = usize::from(e[2]) + 1;
            let body = word(e, 3) as usize;
            let out = &mut ub[first..];
            if C {
                tally.positions += n as u64;
                tally.impacts += n as u64;
            }
            if n < 32 {
                for (&l, &m) in b[body..body + n].iter().zip(&b[body + n..body + 2 * n]) {
                    bump(&mut out[usize::from(l)], w, u16::from(m));
                }
            } else {
                let mut maxima = b[body + 32..body + 32 + n].iter();
                for i in 0..4 {
                    let mut set = load(b, body + 8 * i);
                    while set != 0 {
                        let l = 64 * i + set.trailing_zeros() as usize;
                        set &= set - 1;
                        bump(&mut out[l], w, u16::from(*maxima.next().unwrap()));
                    }
                }
            }
        }
    }
    #[inline]
    fn read<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut ChunkState,
        j: u32,
        w: u16,
        acc: &mut Scores,
        tally: &mut Tally,
    ) {
        let sb = g.sb as usize;
        if s.number != j / 256 {
            if t.sbs.len() == PAD {
                return;
            }
            s.load(t, j / 256, sb);
            if C && s.present {
                tally.positions += s
                    .occupied
                    .iter()
                    .map(|o| u64::from(o.count_ones()))
                    .sum::<u64>();
            }
        }
        let (i, bit) = (j as usize % 256 / 64, j % 64);
        if !s.present || s.occupied[i] >> bit & 1 == 0 {
            return;
        }
        let below = s.occupied[i] & ((1 << bit) - 1);
        let rank = usize::from(s.ranks[i]) + below.count_ones() as usize;
        let (at, v) = (s.containers[rank] as usize, s.values[rank] as usize);
        let k = s.values[rank + 1] as usize - v;
        if C {
            tally.positions += k as u64;
            tally.impacts += k as u64;
        }
        let values = &t.docs[v..v + k];
        if k < sb / 8 {
            for (&x, &v) in t.docs[at..at + k].iter().zip(values) {
                bump(&mut acc[usize::from(x) % 128], w, u16::from(v));
            }
        } else {
            let mut values = values.iter();
            for i in 0..sb.div_ceil(64) {
                let mut set = load(&t.docs, at + 8 * i);
                if sb == 32 {
                    set &= 0xffff_ffff;
                }
                while set != 0 {
                    let x = 64 * i + set.trailing_zeros() as usize;
                    set &= set - 1;
                    bump(&mut acc[x % 128], w, u16::from(*values.next().unwrap()));
                }
            }
        }
    }
}

// ---------------------------------------------------------------- pef

pub struct Pef;

/// Header fields plus the current partition: base and last document, postings before it and
/// in it, bit offset, kind.
#[derive(Default)]
pub struct PefState {
    parts: usize,
    bits: usize,
    values: usize,
    k: usize,
    base: u32,
    upper: u32,
    rank: usize,
    n: usize,
    bit: usize,
    kind: u8,
    ready: bool,
    valid: bool,
}

const PEF_HEADER: usize = 12;

impl PefState {
    #[inline]
    fn open(&mut self, b: &[u8]) {
        self.parts = word(b, 0) as usize;
        self.bits = PEF_HEADER + 13 * self.parts;
        self.values = self.bits + (word(b, 8) as usize).div_ceil(8);
        self.ready = true;
        self.valid = false;
    }
    #[inline]
    fn partition(&mut self, b: &[u8], k: usize) {
        let field = |list: usize, i: usize| word(b, PEF_HEADER + 4 * (list * self.parts + i));
        let (base, rank) = match k {
            0 => (0, 0),
            _ => (field(0, k - 1) + 1, field(1, k - 1) as usize),
        };
        let (upper, end, bit) = (field(0, k), field(1, k) as usize, field(2, k) as usize);
        self.kind = b[PEF_HEADER + 12 * self.parts + k];
        self.k = k;
        self.base = base;
        self.upper = upper;
        self.rank = rank;
        self.n = end - rank;
        self.bit = bit;
        self.valid = true;
    }
    /// Calls `emit(position in the partition, value index)` for the positions in `x0..x1`.
    #[inline(always)]
    fn scan<const C: bool>(
        &self,
        b: &[u8],
        x0: usize,
        x1: usize,
        tally: &mut Tally,
        mut emit: impl FnMut(usize, usize),
    ) {
        let start = 8 * self.bits + self.bit;
        let u = (self.upper - self.base) as usize + 1;
        match self.kind {
            0 => {
                for x in x0..x1 {
                    emit(x, self.rank + x);
                }
                if C {
                    tally.positions += (x1 - x0) as u64;
                }
            }
            1 => {
                let block = x0 / 256;
                let bitmap = start + 16 * ((u - 1) / 256);
                let mut rank = self.rank;
                if block > 0 {
                    rank += bits(b, start + 16 * (block - 1), 16) as usize;
                }
                let mut at = 256 * block;
                while at < x0 {
                    let w = (x0 - at).min(56);
                    rank += bits(b, bitmap + at, w).count_ones() as usize;
                    at += w;
                }
                while at < x1 {
                    let w = (x1 - at).min(56);
                    let mut set = bits(b, bitmap + at, w);
                    if C {
                        tally.positions += u64::from(set.count_ones());
                    }
                    while set != 0 {
                        emit(at + set.trailing_zeros() as usize, rank);
                        rank += 1;
                        set &= set - 1;
                    }
                    at += w;
                }
            }
            kind => {
                let l = usize::from(kind - 2);
                let zeros = ((u - 1) >> l) + 1;
                let lows = start + 16 * ((zeros - 1) / 64);
                let highs = lows + self.n * l;
                let (h0, h1) = (x0 >> l, (x1 - 1) >> l);
                let (mut at, mut bucket) = (0, 0);
                if h0 > 64 {
                    // The sample points at the zero that closes bucket 64 * s.
                    let s = (h0 - 1) / 64;
                    at = bits(b, start + 16 * (s - 1), 16) as usize;
                    bucket = 64 * s;
                }
                // Skip to just after zero number h0 - 1.
                while bucket < h0 {
                    let gaps = !bits(b, highs + at, 56) & ((1 << 56) - 1);
                    let (have, need) = (gaps.count_ones() as usize, h0 - bucket);
                    if have < need {
                        at += 56;
                        bucket += have;
                    } else {
                        at += select_bit(gaps, need - 1) + 1;
                        bucket = h0;
                    }
                }
                let mut rank = at - bucket;
                loop {
                    let mut set = bits(b, highs + at, 56);
                    let mut left = 56;
                    while set != 0 {
                        let gap = set.trailing_zeros() as usize;
                        bucket += gap;
                        if bucket > h1 {
                            return;
                        }
                        if C {
                            tally.positions += 1;
                        }
                        let x = bucket << l | bits(b, lows + rank * l, l) as usize;
                        if x >= x1 {
                            return;
                        }
                        if x >= x0 {
                            emit(x, self.rank + rank);
                        }
                        rank += 1;
                        set >>= gap + 1;
                        left -= gap + 1;
                    }
                    // `left` zeros remain in this word.
                    bucket += left;
                    if bucket > h1 {
                        return;
                    }
                    at += 56;
                }
            }
        }
    }
}

impl Timed for Pef {
    type State = PefState;
    const NAME: &'static str = "pef";
    fn state(_: Geometry) -> PefState {
        PefState::default()
    }
    fn reset(s: &mut PefState) {
        s.ready = false;
    }
    fn maxima<const C: bool>(
        t: &Stored,
        _: Geometry,
        _: &mut PefState,
        w: u16,
        ub: &mut [u16],
        n: &mut Tally,
    ) {
        let b = &t.sbs[..];
        let mut s = PefState::default();
        s.open(b);
        let values = &b[s.values..];
        for k in 0..s.parts {
            s.partition(b, k);
            let out = &mut ub[s.base as usize..=s.upper as usize];
            if C {
                n.impacts += s.n as u64;
            }
            s.scan::<C>(b, 0, out.len(), n, |x, r| {
                bump(&mut out[x], w, u16::from(values[r]));
            });
        }
    }
    #[inline]
    fn read<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut PefState,
        j: u32,
        w: u16,
        acc: &mut Scores,
        n: &mut Tally,
    ) {
        let b = &t.docs[..];
        if !s.ready {
            s.open(b);
        }
        let (start, end) = g.span(j);
        if !(s.valid && s.base <= start && start <= s.upper) {
            let (mut lo, mut hi) = (0, s.parts);
            while lo < hi {
                let mid = (lo + hi) / 2;
                if word(b, PEF_HEADER + 4 * mid) < start {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            if lo == s.parts {
                return;
            }
            s.partition(b, lo);
        }
        let values = &b[s.values..];
        while s.base < end {
            let x0 = start.saturating_sub(s.base) as usize;
            let x1 = (end.min(s.upper + 1) - s.base) as usize;
            let shift = s.base as usize + x0 - start as usize;
            let mut found = 0;
            s.scan::<C>(b, x0, x1, n, |x, r| {
                found += 1;
                bump(&mut acc[(x - x0 + shift) % 128], w, u16::from(values[r]));
            });
            if C {
                n.impacts += found;
            }
            if s.upper + 1 >= end || s.k + 1 == s.parts {
                return;
            }
            s.partition(b, s.k + 1);
        }
    }
}

// ---------------------------------------------------------------- interpolative layouts

/// `NESTED` = `bic_pfor32_sbp_res_dir`, otherwise `bic_pfor32_sbd_res_dir`.
pub struct Bic<const NESTED: bool>;

const FRAME: usize = 128;

struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    #[inline(always)]
    fn read(&mut self, width: usize) -> u32 {
        let x = bits(self.bytes, self.at, width);
        self.at += width;
        x as u32
    }
    /// The middle element of `n` sorted numbers in `lo..end`.
    #[inline(always)]
    fn middle(&mut self, lo: u32, end: u32, n: usize) -> u32 {
        let width = 32 - (end - lo - n as u32).leading_zeros();
        lo + (n / 2) as u32 + self.read(width as usize)
    }
}

#[inline]
fn run(list: &mut [u32], lo: u32) {
    for (slot, d) in list.iter_mut().zip(lo..) {
        *slot = d;
    }
}

/// Interpolative decoding of any length.
fn bic_any(list: &mut [u32], lo: u32, end: u32, b: &mut Bits) {
    if list.is_empty() {
        return;
    }
    if end - lo == list.len() as u32 {
        return run(list, lo);
    }
    let m = list.len() / 2;
    let x = b.middle(lo, end, list.len());
    list[m] = x;
    bic_any(&mut list[..m], lo, x, b);
    bic_any(&mut list[m + 1..], x + 1, end, b);
}

#[inline(always)]
fn bic1(list: &mut [u32; 1], lo: u32, end: u32, b: &mut Bits) {
    list[0] = b.middle(lo, end, 1);
}

/// The same for 2^k - 1 numbers, where the recursion has a fixed shape.
macro_rules! bic_fixed {
    ($name:ident, $n:literal, $half:literal, $inner:ident, $inline:meta) => {
        #[$inline]
        fn $name(list: &mut [u32; $n], lo: u32, end: u32, b: &mut Bits) {
            // A full run takes no bits either way; the test pays off for long lists only.
            if $n > 7 && end - lo == $n {
                return run(list, lo);
            }
            let x = b.middle(lo, end, $n);
            list[$half] = x;
            let (left, right) = list.split_at_mut($half);
            $inner(left.try_into().unwrap(), lo, x, b);
            $inner((&mut right[1..]).try_into().unwrap(), x + 1, end, b);
        }
    };
}
bic_fixed!(bic3, 3, 1, bic1, inline(always));
bic_fixed!(bic7, 7, 3, bic3, inline(always));
bic_fixed!(bic15, 15, 7, bic7, inline);
bic_fixed!(bic31, 31, 15, bic15, inline(never));
bic_fixed!(bic63, 63, 31, bic31, inline(never));
bic_fixed!(bic127, 127, 63, bic63, inline(never));

/// Decodes the frame of `docs.len()` positions at `*at`, none below `lo`.
#[inline]
fn bic_frame(b: &[u8], at: &mut usize, lo: u32, docs: &mut [u32]) {
    let last = lo + varint(b, at);
    let len = varint(b, at) as usize;
    let mut r = Bits {
        bytes: b,
        at: 8 * *at,
    };
    *at += len;
    let (tail, prefix) = docs.split_last_mut().unwrap();
    *tail = last;
    match <&mut [u32; 127]>::try_from(&mut *prefix) {
        Ok(full) => bic127(full, lo, last, &mut r),
        Err(_) => bic_any(prefix, lo, last, &mut r),
    }
}

/// Reads the packed maxima (chunks of 32, one 4-bit width each) front to back.
struct Maxima<'a> {
    b: &'a [u8],
    widths: usize,
    bit: usize,
    m: usize,
    next: usize,
    chunk: [u16; 32],
}

impl<'a> Maxima<'a> {
    fn new(b: &'a [u8], start: usize, m: usize) -> Self {
        Self {
            b,
            widths: start,
            bit: 8 * (start + m.div_ceil(64)),
            m,
            next: 0,
            chunk: [0; 32],
        }
    }
    #[inline(always)]
    fn next(&mut self) -> u16 {
        let i = self.next % 32;
        if i == 0 {
            let w = width(&self.b[self.widths..], self.next / 32);
            let n = (self.m - self.next).min(32);
            for (k, v) in self.chunk[..n].iter_mut().enumerate() {
                *v = bits(self.b, self.bit + k * w, w) as u16;
            }
            self.bit += n * w;
        }
        self.next += 1;
        self.chunk[i]
    }
}

pub struct BicState {
    ready: bool,
    valid: bool,
    /// Postings, directory start, chunk headers start, chunk payload start.
    n: usize,
    dir: usize,
    headers: usize,
    payload: usize,
    /// Superblock level: packed maxima start, count, end.
    maxima: usize,
    m: usize,
    end: usize,
    /// Current frame.
    i: usize,
    lo: u32,
    len: usize,
    docs: [u32; FRAME],
    rank: usize,
    value_bit: usize,
    /// Which of the frame's four value chunks are decoded.
    have: u8,
    residuals: [u8; FRAME],
}

impl BicState {
    fn open<const NESTED: bool>(&mut self, t: &Stored) {
        let b = &t.docs[..];
        self.ready = true;
        self.valid = false;
        self.n = word(b, 0) as usize;
        let frames = self.n.div_ceil(FRAME);
        self.dir = b.len() - PAD - 16 * frames;
        let mut at = word(b, self.dir + 16 * (frames - 1) + 4) as usize;
        varint(b, &mut at);
        let len = varint(b, &mut at) as usize;
        self.headers = at + len;
        self.payload = self.headers + self.n.div_ceil(32);
        (self.maxima, self.end) = if NESTED {
            (4, 4 + word(&t.sbs, 0) as usize)
        } else {
            (0, t.sbs.len() - PAD)
        };
        self.m = word(&t.sbs, self.end - 4) as usize;
    }
    #[inline]
    fn frame<const C: bool>(&mut self, b: &[u8], i: usize, n: &mut Tally) {
        let e = self.dir + 16 * i;
        self.i = i;
        self.lo = if i == 0 { 0 } else { word(b, e - 16) + 1 };
        self.len = FRAME.min(self.n - FRAME * i);
        let mut at = word(b, e + 4) as usize;
        bic_frame(b, &mut at, self.lo, &mut self.docs[..self.len]);
        self.value_bit = word(b, e + 8) as usize;
        self.rank = word(b, e + 12) as usize;
        self.have = 0;
        self.valid = true;
        if C {
            n.positions += self.len as u64;
        }
    }
    #[inline]
    fn maximum(&self, b: &[u8], rank: usize) -> u8 {
        let c = rank / 32;
        let group = c / 8;
        let mut bit = 0;
        if group > 0 {
            let samples = self.end - 4 * self.m.div_ceil(256);
            bit = word(b, samples + 4 * (group - 1)) as usize;
        }
        let widths = load(b, self.maxima + 4 * group);
        for k in 0..c % 8 {
            bit += 32 * (widths >> (4 * k) & 15) as usize;
        }
        let w = (widths >> (4 * (c % 8)) & 15) as usize;
        let payload = self.maxima + self.m.div_ceil(64);
        bits(b, 8 * payload + bit + rank % 32 * w, w) as u8
    }
    #[inline]
    fn chunk(&mut self, b: &[u8], c: usize) {
        let headers = self.headers + 4 * self.i;
        let before: usize = b[headers..headers + c]
            .iter()
            .map(|&h| patched_bits(h))
            .sum();
        let h = b[headers + c];
        let width = usize::from(h & 15);
        let mut r = Bits {
            bytes: b,
            at: 8 * self.payload + self.value_bit + before,
        };
        let out = &mut self.residuals[32 * c..self.len.min(32 * c + 32)];
        for (k, v) in out.iter_mut().enumerate() {
            *v = bits(b, r.at + k * width, width) as u8;
        }
        r.at += out.len() * width;
        for _ in 0..h >> 4 {
            let j = r.read(5) as usize;
            out[j] |= (r.read(8 - width) << width) as u8;
        }
    }
}

impl<const NESTED: bool> Timed for Bic<NESTED> {
    type State = BicState;
    const NAME: &'static str = if NESTED {
        "bic_pfor32_sbp_res_dir"
    } else {
        "bic_pfor32_sbd_res_dir"
    };
    fn state(_: Geometry) -> BicState {
        BicState {
            ready: false,
            valid: false,
            n: 0,
            dir: 0,
            headers: 0,
            payload: 0,
            maxima: 0,
            m: 0,
            end: 0,
            i: 0,
            lo: 0,
            len: 0,
            docs: [0; FRAME],
            rank: 0,
            value_bit: 0,
            have: 0,
            residuals: [0; FRAME],
        }
    }
    fn reset(s: &mut BicState) {
        s.ready = false;
    }
    fn maxima<const C: bool>(
        t: &Stored,
        g: Geometry,
        _: &mut BicState,
        w: u16,
        ub: &mut [u16],
        n: &mut Tally,
    ) {
        let b = &t.sbs[..];
        if b.len() == PAD {
            return;
        }
        let mut docs = [0; FRAME];
        let mut lo = 0;
        if NESTED {
            let inner = 4 + word(b, 0) as usize;
            let mut left = word(b, inner) as usize;
            let mut at = inner + 4;
            let mut maxima = Maxima::new(b, 4, left);
            if C {
                n.positions += left as u64;
                n.impacts += left as u64;
            }
            while left > 0 {
                let docs = &mut docs[..left.min(FRAME)];
                bic_frame(b, &mut at, lo, docs);
                lo = docs[docs.len() - 1] + 1;
                left -= docs.len();
                for &j in &*docs {
                    bump(&mut ub[j as usize], w, maxima.next());
                }
            }
        } else {
            // Decode every document to learn which superblocks are occupied.
            let mut left = word(&t.docs, 0) as usize;
            let mut at = 4;
            let m = word(b, b.len() - PAD - 4) as usize;
            let mut maxima = Maxima::new(b, 0, m);
            if C {
                n.positions += left as u64;
                n.impacts += m as u64;
            }
            let shift = g.sb.trailing_zeros();
            let mut last = u32::MAX;
            while left > 0 {
                let docs = &mut docs[..left.min(FRAME)];
                bic_frame(&t.docs, &mut at, lo, docs);
                lo = docs[docs.len() - 1] + 1;
                left -= docs.len();
                for &d in &*docs {
                    let j = d >> shift;
                    if j != last {
                        last = j;
                        bump(&mut ub[j as usize], w, maxima.next());
                    }
                }
            }
        }
    }
    #[inline]
    fn read<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut BicState,
        j: u32,
        w: u16,
        acc: &mut Scores,
        n: &mut Tally,
    ) {
        if t.sbs.len() == PAD {
            return;
        }
        if !s.ready {
            s.open::<NESTED>(t);
        }
        let b = &t.docs[..];
        let (start, end) = g.span(j);
        let frames = s.n.div_ceil(FRAME);
        if !(s.valid && s.lo <= start && start <= s.docs[s.len - 1]) {
            let (mut lo, mut hi) = (0, frames);
            while lo < hi {
                let mid = (lo + hi) / 2;
                if word(b, s.dir + 16 * mid) < start {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            if lo == frames {
                return;
            }
            s.frame::<C>(b, lo, n);
        }
        let shift = g.sb.trailing_zeros();
        let mut max = None;
        loop {
            let docs = &s.docs[..s.len];
            let lo = docs.partition_point(|&d| d < start);
            let hi = lo + docs[lo..].partition_point(|&d| d < end);
            let last = docs[s.len - 1];
            if lo < hi {
                let max = *max.get_or_insert_with(|| {
                    let steps = docs[..lo].iter().zip(&docs[1..=lo]);
                    let new: u32 = steps
                        .map(|(a, b)| u32::from(a >> shift != b >> shift))
                        .sum();
                    if C {
                        n.impacts += 1;
                    }
                    s.maximum(&t.sbs, s.rank + new as usize)
                });
                for c in lo / 32..=(hi - 1) / 32 {
                    if s.have >> c & 1 == 0 {
                        s.have |= 1 << c;
                        s.chunk(b, c);
                        if C {
                            n.impacts += (s.len - 32 * c).min(32) as u64;
                        }
                    }
                }
                for (&d, &r) in s.docs[lo..hi].iter().zip(&s.residuals[lo..hi]) {
                    bump(&mut acc[(d - start) as usize % 128], w, u16::from(max - r));
                }
            }
            if last + 1 >= end || s.i + 1 == frames {
                return;
            }
            s.frame::<C>(b, s.i + 1, n);
        }
    }
}
