//! Readers of `bic_pfor32_sbd_res_dir`: interpolative positions, patched residuals. Shared with
//! `bic_pfor32_sbp_res_dir`, which is the same with `NESTED = true`.

use crate::access::probe::{Level, Probe};
use crate::access::timed::{PAD, Scores, Stored, Tally, Timed, bits, bump, load, varint};
use crate::access::{Cursor, Geometry, Layout, MaximaRead};
use crate::bs1::formats::bic_pfor32_sbd_dir::{patched_bits, unpack, width, word};
use crate::bs1::formats::bic_vpack32_sbd::{Reader as BitReader, decode_bic};
use crate::bs1::{Bs1Format, Posting, formats};
use Level::{Documents, Superblocks};

/// Interpolative positions in frames of 128, patched residuals in chunks of 32, and a 16-byte
/// directory entry per frame. `nested` = `bic_pfor32_sbp_res_dir`, which wraps the superblock
/// level and adds the coded superblock numbers. A residual needs the superblock's maximum,
/// so every one-superblock read fetches that maximum again. The cursor keeps the last frame.
pub struct Bic<const NESTED: bool>;

pub type Reader = Bic<false>;

const FRAME: usize = 128;

fn counted_varint(p: &mut Probe, level: Level, at: &mut usize) -> u32 {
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
fn counted_frame(p: &mut Probe, level: Level, at: &mut usize, lo: u32, docs: &mut [u32]) {
    let last = lo + counted_varint(p, level, at);
    let len = counted_varint(p, level, at) as usize;
    let payload = p.get(level, *at..*at + len);
    *at += len;
    p.items.positions += docs.len() as u64;
    let (tail, prefix) = docs.split_last_mut().unwrap();
    *tail = last;
    decode_bic(prefix, lo, last, &mut BitReader::new(payload));
}

/// Decodes a whole position stream (count, then frames). Returns the byte after it.
fn bic_positions(p: &mut Probe, level: Level, mut at: usize) -> (Vec<u32>, usize) {
    let mut docs = vec![0; p.u32(level, at) as usize];
    at += 4;
    let mut lo = 0;
    for frame in docs.chunks_mut(FRAME) {
        counted_frame(p, level, &mut at, lo, frame);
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
        counted_varint(p, Documents, &mut at);
        let len = counted_varint(p, Documents, &mut at) as usize;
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
        counted_frame(p, Documents, &mut at, lo, &mut docs);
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
                let mut r = BitReader::new(p.get(Documents, bit / 8..end.div_ceil(8)));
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

impl<const NESTED: bool> Layout for Bic<NESTED> {
    fn format(&self) -> &'static dyn Bs1Format {
        if NESTED {
            &formats::bic_pfor32_sbp_res_dir::BicPfor32SbpResDir
        } else {
            &formats::bic_pfor32_sbd_res_dir::BicPfor32SbdResDir
        }
    }
    fn maxima_read(&self) -> MaximaRead {
        if NESTED {
            MaximaRead::SuperblockLevel
        } else {
            MaximaRead::FullDecode
        }
    }
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
        if p.len(Superblocks) == 0 {
            return Vec::new();
        }
        let (occupied, at, end) = if NESTED {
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
            nested: NESTED,
            header: None,
            frame: None,
        })
    }
}

// ---------------- the timed reader: the same steps without logging ----------------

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
