//! Readers of `pef`: partitioned Elias-Fano positions and one byte per value.

use crate::access::probe::{Level, Probe};
use crate::access::timed::{Scores, Stored, Tally, Timed, bits, bump, select_bit};
use crate::access::{Cursor, Geometry, Layout};
use crate::bs1::formats::bic_pfor32_sbd_dir::word;
use crate::bs1::{Bs1Format, Posting, formats};
use Level::{Documents, Superblocks};

/// Partitioned Elias-Fano (`lab::pef`, `PartitionedEf::to_bytes`). The four fields stored per
/// partition (last document, rank, bit offset, kind) act as a directory: binary search on the
/// last documents, then a scan inside the partition from a sampled rank or select.
pub struct Reader;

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

impl Layout for Reader {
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

// ---------------- the timed reader: the same steps without logging ----------------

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

impl Timed for Reader {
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
