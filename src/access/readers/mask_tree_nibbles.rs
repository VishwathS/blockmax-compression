//! Readers of `mask_tree_nibbles`: positions as a tree of bit masks, values as low halves and
//! packed high halves.
//!
//! No count is stored, so the place of a superblock follows from the masks and maxima of the
//! occupied superblocks before it in its chunk of 512. Reads come in increasing order, so the
//! cursor keeps running sums and only ever works on the superblocks up to the one it reads.
//! `blocks` is not touched before the first occupied superblock of a chunk.
//!
//! The timed reader uses AVX2 and BMI2 (`pdep` puts child masks back at their places), and
//! has a scalar path for CPUs without them. The code that joins the halves is a copy of the
//! private one of `sb_containers_nibbles_implied`.

use crate::access::probe::{Level, Probe};
use crate::access::timed::{PAD, Scores, Stored, Tally, Timed, bits, bump};
use crate::access::{Cursor, Geometry, Layout};
use crate::bs1::formats::bic_pfor32_sbd_dir::word;
use crate::bs1::formats::mask_tree_nibbles::{
    CHUNK, ENTRY, chunk_bitmap, count_bits, root, roots_len, set_bits, superblock_bitmap,
};
use crate::bs1::formats::sb_containers_nibbles::{high_width, join};
use crate::bs1::{Bs1Format, Posting, formats};
use Level::{Documents, Superblocks};

pub struct Reader;

/// Where the parts of a chunk are in the document level.
#[derive(Clone, Copy, Default)]
struct Parts {
    roots: usize,
    leaves: usize,
    lows: usize,
    highs: usize,
}

/// Sums over the first `next` occupied superblocks of a chunk.
#[derive(Clone, Copy, Default)]
struct Before {
    next: usize,
    leaves: usize,
    /// Stored values, and bits of their high halves.
    stored: usize,
    bits: usize,
}

impl Before {
    /// Adds a superblock with `leaves` leaves, `docs` documents and maximum `max`.
    fn add(&mut self, leaves: usize, docs: usize, max: u8) {
        self.next += 1;
        self.leaves += leaves;
        if docs > 1 {
            self.stored += docs;
            self.bits += docs * high_width(max);
        }
    }
}

struct TreeChunk {
    number: u32,
    occupied: [u64; 8],
    maxima_at: usize,
    blocks_at: usize,
    /// `None` until the first occupied superblock is read.
    parts: Option<Parts>,
    before: Before,
}

struct TreeCursor {
    g: Geometry,
    entries: Option<usize>,
    chunk: Option<TreeChunk>,
    /// Chunk number known to be absent.
    absent: Option<u32>,
}

/// The occupied superblocks of the chunk with top mask `top` and body at `at`, and the place
/// of its maxima.
fn read_masks(p: &mut Probe, top: u8, at: usize) -> ([u64; 8], usize) {
    let ones = |masks: &[u8]| masks.iter().map(|m| m.count_ones() as usize).sum::<usize>();
    let middle = at + ones(&[top]);
    let end = middle + ones(p.get(Superblocks, at..middle));
    let (words, len) = chunk_bitmap(top, p.get(Superblocks, at..end));
    debug_assert_eq!(at + len, end);
    p.items.positions += count_bits(&words) as u64;
    (words, end)
}

impl TreeCursor {
    /// Finds chunk `number` and reads its masks.
    fn enter(&mut self, p: &mut Probe, number: u32) -> Option<TreeChunk> {
        let entries = *self.entries.get_or_insert_with(|| {
            let count = p.get(Superblocks, 0..2);
            usize::from(u16::from_le_bytes([count[0], count[1]]))
        });
        let (mut lo, mut hi) = (0, entries);
        while lo < hi {
            let mid = (lo + hi) / 2;
            let at = 2 + ENTRY * mid;
            let e = p.get(Superblocks, at..at + 2);
            p.items.directory += 1;
            match u32::from(u16::from_le_bytes([e[0], e[1]])).cmp(&number) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => {
                    let e = p.get(Superblocks, at..at + ENTRY);
                    let (occupied, maxima_at) = read_masks(p, e[2], word(e, 3) as usize);
                    return Some(TreeChunk {
                        number,
                        occupied,
                        maxima_at,
                        blocks_at: word(e, 7) as usize,
                        parts: None,
                        before: Before::default(),
                    });
                }
            }
        }
        None
    }
}

impl Cursor for TreeCursor {
    fn read(&mut self, p: &mut Probe, j: u32, out: &mut Vec<Posting>) {
        let (sb, number) = (self.g.sb as usize, j / CHUNK);
        if p.len(Superblocks) == 0 || self.absent == Some(number) {
            return;
        }
        if self.chunk.as_ref().is_none_or(|c| c.number != number) {
            self.chunk = self.enter(p, number);
        }
        let Some(c) = &mut self.chunk else {
            self.absent = Some(number);
            return;
        };
        let local = j % CHUNK;
        if c.occupied[local as usize / 64] >> (local % 64) & 1 == 0 {
            return;
        }
        let rank = set_bits(&c.occupied).take_while(|&i| i < local).count();
        let n = count_bits(&c.occupied);
        let parts = *c.parts.get_or_insert_with(|| {
            // All roots are needed to find the end of the leaves.
            let roots = c.blocks_at + 2;
            let len = p.get(Documents, c.blocks_at..roots);
            let len = usize::from(u16::from_le_bytes([len[0], len[1]]));
            let leaves = roots + roots_len(n, sb);
            let masks = p.get(Documents, roots..leaves);
            p.items.directory += n as u64;
            let lows = leaves + masks.iter().map(|m| m.count_ones() as usize).sum::<usize>();
            Parts {
                roots,
                leaves,
                lows,
                highs: lows + len,
            }
        });
        if rank < c.before.next {
            c.before = Before::default();
        }
        let first = c.before.next;
        let maxima = p.get(Superblocks, c.maxima_at + first..c.maxima_at + rank + 1);
        p.items.impacts += maxima.len() as u64;
        p.items.directory += maxima.len() as u64;
        let roots = p.get(Documents, parts.roots..parts.leaves);
        let leaves = |p: &mut Probe, before: &Before, i: usize| {
            let at = parts.leaves + before.leaves;
            let len = root(roots, i, sb).count_ones() as usize;
            superblock_bitmap(root(roots, i, sb), p.get(Documents, at..at + len))
        };
        for (i, &max) in (first..rank).zip(maxima) {
            let docs = count_bits(&leaves(p, &c.before, i));
            c.before
                .add(root(roots, i, sb).count_ones() as usize, docs, max);
        }

        let bitmap = leaves(p, &c.before, rank);
        let (k, max) = (count_bits(&bitmap), maxima[rank - first]);
        let docs = set_bits(&bitmap).map(|d| j * self.g.sb + d);
        p.items.positions += k as u64;
        if k == 1 {
            // One document: its value is the maximum, which was decoded above.
            out.extend(docs.map(|d| (d, max)));
        } else {
            let (width, start, bit) = (high_width(max), c.before.stored, c.before.bits);
            let lows = parts.lows + start / 2..parts.lows + (start + k).div_ceil(2);
            let lows = p.get(Documents, lows);
            // Without high halves no byte is read, even if `bit` is in the middle of one.
            let highs = if width == 0 {
                &[]
            } else {
                let range = parts.highs + bit / 8..parts.highs + (bit + k * width).div_ceil(8);
                p.get(Documents, range)
            };
            p.items.impacts += k as u64;
            out.extend(docs.zip(join(lows, start % 2, highs, bit % 8, width, k)));
        }
        c.before
            .add(root(roots, rank, sb).count_ones() as usize, k, max);
    }
    fn forget(&mut self) {
        self.entries = None;
        self.chunk = None;
        self.absent = None;
    }
}

impl Layout for Reader {
    fn format(&self) -> &'static dyn Bs1Format {
        &formats::mask_tree_nibbles::MaskTreeNibbles
    }
    fn read_maxima(&self, _: Geometry, p: &mut Probe) -> Vec<Posting> {
        let mut out = Vec::new();
        if p.len(Superblocks) == 0 {
            return out;
        }
        let count = p.get(Superblocks, 0..2);
        let count = usize::from(u16::from_le_bytes([count[0], count[1]]));
        for e in p.get(Superblocks, 2..2 + ENTRY * count).chunks(ENTRY) {
            let first = u32::from(u16::from_le_bytes([e[0], e[1]])) * CHUNK;
            let (words, at) = read_masks(p, e[2], word(e, 3) as usize);
            let maxima = p.get(Superblocks, at..at + count_bits(&words));
            p.items.directory += 1;
            p.items.impacts += maxima.len() as u64;
            let numbers = set_bits(&words).map(|i| first + i);
            out.extend(numbers.zip(maxima.iter().copied()));
        }
        out
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        Box::new(TreeCursor {
            g,
            entries: None,
            chunk: None,
            absent: None,
        })
    }
}

// ---------------- the timed reader: the same steps without logging ----------------

pub struct State {
    /// True only if the CPU has the features that [`avx2`] needs.
    simd: bool,
    entries: usize,
    /// Chunk number the fields below describe.
    number: u32,
    /// All zero if the term does not have the chunk.
    occupied: [u64; 8],
    /// Occupied superblocks before each word of `occupied`, and in the chunk.
    ranks: [u16; 8],
    n: usize,
    maxima_at: usize,
    blocks_at: usize,
    /// False until `parts` is filled in, at the first occupied superblock read.
    ready: bool,
    parts: Parts,
    before: Before,
}

/// One superblock, ready to be added to the scores.
struct Found {
    bitmap: [u64; 2],
    docs: usize,
    max: u8,
    /// First low half, counted in half-bytes from the start of the level.
    low: usize,
    /// First bit of the high halves, from the start of the level.
    high: usize,
}

impl State {
    /// Place of the entry of chunk `number`, if the term has it.
    fn find(&mut self, b: &[u8], number: u32) -> Option<usize> {
        if b.len() == PAD {
            return None;
        }
        if self.entries == usize::MAX {
            self.entries = usize::from(u16::from_le_bytes([b[0], b[1]]));
        }
        let (mut lo, mut hi) = (0, self.entries);
        while lo < hi {
            let mid = (lo + hi) / 2;
            let at = 2 + ENTRY * mid;
            match u32::from(u16::from_le_bytes([b[at], b[at + 1]])).cmp(&number) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Some(at),
            }
        }
        None
    }

    /// Makes chunk `number` the current one, without touching the document level.
    fn enter<const C: bool>(&mut self, t: &Stored, number: u32, tally: &mut Tally) {
        self.number = number;
        self.occupied = [0; 8];
        self.ready = false;
        self.before = Before::default();
        let b = &t.sbs[..];
        let Some(at) = self.find(b, number) else {
            return;
        };
        let body = word(b, at + 3) as usize;
        self.blocks_at = word(b, at + 7) as usize;
        let (words, masks) = 'masks: {
            #[cfg(target_arch = "x86_64")]
            if self.simd {
                // SAFETY: `simd` is true only if the CPU has the features.
                break 'masks unsafe { avx2::chunk_bitmap(b[at + 2], b, body) };
            }
            chunk_bitmap(b[at + 2], &b[body..])
        };
        self.occupied = words;
        self.maxima_at = body + masks;
        self.n = 0;
        for (rank, w) in self.ranks.iter_mut().zip(words) {
            *rank = self.n as u16;
            self.n += w.count_ones() as usize;
        }
        if C {
            tally.positions += self.n as u64;
        }
    }

    /// Whether the term has postings in superblock `j` of the current chunk.
    #[inline(always)]
    fn has(&self, j: u32) -> bool {
        self.occupied[j as usize % 512 / 64] >> (j % 64) & 1 == 1
    }

    /// Rank of superblock `j`, which must be occupied (see [`Self::has`]).
    #[inline(always)]
    fn rank(&self, j: u32) -> usize {
        let i = j as usize % 512 / 64;
        let below = self.occupied[i] & ((1 << (j % 64)) - 1);
        usize::from(self.ranks[i]) + below.count_ones() as usize
    }

    /// Fills in `parts` from the number of leaves of the chunk.
    #[inline(always)]
    fn set_parts(&mut self, docs: &[u8], sb: usize, leaves: usize) {
        let at = self.blocks_at;
        let len = usize::from(u16::from_le_bytes([docs[at], docs[at + 1]]));
        let leaves_at = at + 2 + roots_len(self.n, sb);
        self.parts = Parts {
            roots: at + 2,
            leaves: leaves_at,
            lows: leaves_at + leaves,
            highs: leaves_at + leaves + len,
        };
        self.ready = true;
    }

    /// Moves the sums up to rank `rank` and finds that superblock, without BMI2.
    fn locate_scalar(&mut self, t: &Stored, sb: usize, rank: usize) -> Found {
        let docs = &t.docs[..];
        if !self.ready {
            let roots = &docs[self.blocks_at + 2..][..roots_len(self.n, sb)];
            let leaves = roots.iter().map(|m| m.count_ones() as usize).sum();
            self.set_parts(docs, sb, leaves);
        }
        loop {
            let i = self.before.next;
            let root = root(&docs[self.parts.roots..], i, sb);
            let leaves = &docs[self.parts.leaves + self.before.leaves..];
            let count = root.count_ones() as usize;
            let k = leaves[..count].iter().map(|m| m.count_ones() as usize);
            let (k, max) = (k.sum(), t.sbs[self.maxima_at + i]);
            let found = Found {
                bitmap: if i == rank {
                    superblock_bitmap(root, leaves)
                } else {
                    [0; 2]
                },
                docs: k,
                max,
                low: 2 * self.parts.lows + self.before.stored,
                high: 8 * self.parts.highs + self.before.bits,
            };
            self.before.add(count, k, max);
            if i == rank {
                return found;
            }
        }
    }
}

/// Adds the value of a superblock's only document, which is the maximum.
#[inline(always)]
fn add_single(f: &Found, w: u16, acc: &mut Scores) {
    let [a, b] = f.bitmap;
    let slot = if a != 0 {
        a.trailing_zeros()
    } else {
        64 + b.trailing_zeros()
    };
    bump(&mut acc[slot as usize % 128], w, u16::from(f.max));
}

/// Adds the values of a superblock with 2 or more documents, one at a time.
fn add_scalar(docs: &[u8], f: &Found, w: u16, acc: &mut Scores) {
    let width = high_width(f.max);
    for (i, slot) in set_bits(&f.bitmap).enumerate() {
        let low = bits(docs, 4 * (f.low + i), 4);
        let high = bits(docs, f.high + i * width, width);
        bump(&mut acc[slot as usize], w, (low | high << 4) as u16);
    }
}

fn maxima_scalar<const C: bool>(t: &Stored, w: u16, ub: &mut [u16], tally: &mut Tally) {
    let b = &t.sbs[..];
    if b.len() == PAD {
        return;
    }
    let entries = usize::from(u16::from_le_bytes([b[0], b[1]]));
    for e in b[2..2 + ENTRY * entries].as_chunks::<ENTRY>().0 {
        let first = 512 * usize::from(u16::from_le_bytes([e[0], e[1]]));
        let body = &b[word(e, 3) as usize..];
        let (words, masks) = chunk_bitmap(e[2], body);
        for (i, &m) in set_bits(&words).zip(&body[masks..]) {
            bump(&mut ub[first + i as usize], w, u16::from(m));
        }
        if C {
            let n = count_bits(&words) as u64;
            tally.positions += n;
            tally.impacts += n;
        }
    }
}

impl Timed for Reader {
    type State = State;
    const NAME: &'static str = "mask_tree_nibbles";
    fn state(_: Geometry) -> State {
        State {
            #[cfg(target_arch = "x86_64")]
            simd: avx2::available(),
            #[cfg(not(target_arch = "x86_64"))]
            simd: false,
            entries: usize::MAX,
            number: u32::MAX,
            occupied: [0; 8],
            ranks: [0; 8],
            n: 0,
            maxima_at: 0,
            blocks_at: 0,
            ready: false,
            parts: Parts::default(),
            before: Before::default(),
        }
    }
    fn reset(s: &mut State) {
        s.entries = usize::MAX;
        s.number = u32::MAX;
    }
    fn maxima<const C: bool>(
        t: &Stored,
        _: Geometry,
        s: &mut State,
        w: u16,
        ub: &mut [u16],
        n: &mut Tally,
    ) {
        #[cfg(target_arch = "x86_64")]
        if s.simd {
            // SAFETY: `simd` is true only if the CPU has the features.
            return unsafe { avx2::maxima::<C>(t, w, ub, n) };
        }
        let _ = s;
        maxima_scalar::<C>(t, w, ub, n);
    }
    #[inline]
    fn read<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut State,
        j: u32,
        w: u16,
        acc: &mut Scores,
        tally: &mut Tally,
    ) {
        if s.number != j / CHUNK {
            s.enter::<C>(t, j / CHUNK, tally);
        }
        // Empty superblocks stop here.
        if !s.has(j) {
            return;
        }
        let (sb, rank) = (g.sb as usize, s.rank(j));
        if rank < s.before.next {
            // Only if a superblock is read twice.
            s.before = Before::default();
        }
        if C {
            // The maxima that the sums need.
            tally.impacts += (rank + 1 - s.before.next) as u64;
        }
        let k = 'add: {
            #[cfg(target_arch = "x86_64")]
            if s.simd {
                // SAFETY: `simd` is true only if the CPU has the features.
                break 'add unsafe {
                    match sb {
                        32 => avx2::read::<32>(s, t, rank, w, acc),
                        64 => avx2::read::<64>(s, t, rank, w, acc),
                        _ => avx2::read::<128>(s, t, rank, w, acc),
                    }
                };
            }
            let f = s.locate_scalar(t, sb, rank);
            if f.docs == 1 {
                add_single(&f, w, acc);
            } else {
                add_scalar(&t.docs, &f, w, acc);
            }
            f.docs
        };
        if C {
            // The value of a single document was counted with the maxima.
            tally.positions += k as u64;
            tally.impacts += if k == 1 { 0 } else { k as u64 };
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    use std::arch::x86_64::*;

    use super::{ENTRY, Found, State, add_single};
    use crate::access::timed::{PAD, Scores, Stored, Tally, bump, load};
    use crate::bs1::formats::bic_pfor32_sbd_dir::word;
    use crate::bs1::formats::mask_tree_nibbles::roots_len;

    pub fn available() -> bool {
        is_x86_feature_detected!("avx2")
            && is_x86_feature_detected!("bmi2")
            && is_x86_feature_detected!("popcnt")
    }

    /// For each bitmap byte, the `pshufb` pattern that moves the next values to the slots of
    /// its set bits: slot `i` takes value number (set bits below `i`). A clear bit has 0x80,
    /// which gives a zero. (Copy of the table in `sb_containers_simd`.)
    static SLOTS: [u64; 256] = slots();

    const fn slots() -> [u64; 256] {
        let mut table = [0; 256];
        let mut byte = 0;
        while byte < 256 {
            let (mut slot, mut next) = (0, 0u64);
            while slot < 8 {
                let from = if byte >> slot & 1 == 1 { next } else { 0x80 };
                next += (byte >> slot & 1) as u64;
                table[byte] |= from << (8 * slot);
                slot += 1;
            }
            byte += 1;
        }
        table
    }

    /// `high_width` of every maximum.
    static WIDTHS: [u8; 256] = widths();

    const fn widths() -> [u8; 256] {
        let mut table = [0; 256];
        let mut max = 16;
        while max < 256 {
            table[max] = (max >> 4).ilog2() as u8 + 1;
            max += 1;
        }
        table
    }

    /// Byte `i` of the result is the next byte of `children` if bit `i` of `mask` is set.
    #[inline]
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    fn spread(mask: u64, children: u64) -> u64 {
        // A one in every byte to fill, times 255: all bits of those bytes.
        let bytes = _pdep_u64(mask, 0x0101_0101_0101_0101) * 255;
        _pdep_u64(children, bytes)
    }

    /// The occupied superblocks of a chunk, and the length of its masks, which start at
    /// `b[body]`. Each load starts at most at the first byte after the masks.
    #[inline]
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    pub fn chunk_bitmap(top: u8, b: &[u8], body: usize) -> ([u64; 8], usize) {
        let middle = spread(u64::from(top), load(b, body)).to_le_bytes();
        let mut at = body + top.count_ones() as usize;
        let mut words = [0; 8];
        for (word, mask) in words.iter_mut().zip(middle) {
            *word = spread(u64::from(mask), load(b, at));
            at += mask.count_ones() as usize;
        }
        (words, at - body)
    }

    /// Adds `w` times the values that start at `b[at]` to the slots whose bits are set in
    /// `bitmap`. The loads start at most at the end of the values, and at least 8 bytes must
    /// follow them. Returns the end of the values. (After `expand` in `sb_containers_simd`.)
    #[inline]
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    fn expand(out: &mut [u16], bitmap: u64, b: &[u8], mut at: usize, w: u16) -> usize {
        let w = _mm256_set1_epi16(w as i16);
        // The values of `hi` are in the upper 8 bytes of the register: add 8 to its patterns
        // (0x80 becomes 0x88, which still gives a zero).
        let upper = _mm_set_epi64x(0x0808_0808_0808_0808, 0);
        let bytes = bitmap.to_le_bytes();
        for (out, &[lo, hi]) in out
            .as_chunks_mut::<16>()
            .0
            .iter_mut()
            .zip(bytes.as_chunks().0)
        {
            let middle = at + lo.count_ones() as usize;
            let values = _mm_set_epi64x(load(b, middle) as i64, load(b, at) as i64);
            at = middle + hi.count_ones() as usize;
            let pattern =
                _mm_set_epi64x(SLOTS[usize::from(hi)] as i64, SLOTS[usize::from(lo)] as i64);
            let pattern = _mm_or_si128(pattern, upper);
            let placed = _mm256_cvtepu8_epi16(_mm_shuffle_epi8(values, pattern));
            let add = _mm256_mullo_epi16(placed, w);
            let out: *mut __m256i = out.as_mut_ptr().cast();
            // SAFETY: `out` points to 16 u16, which are 32 bytes; no alignment is needed.
            unsafe { _mm256_storeu_si256(out, _mm256_adds_epu16(_mm256_loadu_si256(out), add)) };
        }
        at
    }

    /// The whole pass over a term's maxima.
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    pub fn maxima<const C: bool>(t: &Stored, w: u16, ub: &mut [u16], tally: &mut Tally) {
        let b = &t.sbs[..];
        if b.len() == PAD {
            return;
        }
        let entries = usize::from(u16::from_le_bytes([b[0], b[1]]));
        for e in b[2..2 + ENTRY * entries].as_chunks::<ENTRY>().0 {
            let first = 512 * usize::from(u16::from_le_bytes([e[0], e[1]]));
            let body = word(e, 3) as usize;
            let (words, masks) = chunk_bitmap(e[2], b, body);
            let n: usize = words.iter().map(|w| w.count_ones() as usize).sum();
            let mut at = body + masks;
            let out = &mut ub[first..];
            if C {
                tally.positions += n as u64;
                tally.impacts += n as u64;
            }
            if n < 64 {
                for (i, mut word) in words.into_iter().enumerate() {
                    while word != 0 {
                        let slot = 64 * i + word.trailing_zeros() as usize;
                        bump(&mut out[slot], w, u16::from(b[at]));
                        at += 1;
                        word &= word - 1;
                    }
                }
            } else if let Some(out) = out.first_chunk_mut::<512>() {
                for (out, word) in out.as_chunks_mut::<64>().0.iter_mut().zip(words) {
                    at = expand(out, word, b, at, w);
                }
            } else {
                // The collection ends inside this chunk: go through a full-size array.
                let mut full = [0u16; 512];
                for (out, word) in full.as_chunks_mut::<64>().0.iter_mut().zip(words) {
                    at = expand(out, word, b, at, w);
                }
                for (o, x) in out.iter_mut().zip(full) {
                    *o = o.saturating_add(x);
                }
            }
        }
    }

    /// Set bits in the `len` bytes from `at` on.
    #[inline]
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    fn count_range(b: &[u8], at: usize, len: usize) -> usize {
        let mut sum = 0;
        for i in (0..len).step_by(8) {
            // `_bzhi_u64` keeps the lowest bits: all 64 of them if asked for 64 or more, but
            // it only looks at the low 8 bits of the number.
            let keep = 8 * (len - i).min(8) as u32;
            sum += _bzhi_u64(load(b, at + i), keep).count_ones() as usize;
        }
        sum
    }

    /// Root number `i` of the roots at `at`.
    #[inline]
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    fn root<const S: usize>(b: &[u8], at: usize, i: usize) -> u64 {
        match S {
            32 => load(b, at + i / 2) >> (4 * (i % 2)) & 15,
            64 => load(b, at + i) & 0xff,
            _ => load(b, at + 2 * i) & 0xffff,
        }
    }

    /// The `count` leaves at `at`, as two words. The loads start at most 8 bytes after a
    /// stored leaf, so the 16 bytes of padding cover them.
    #[inline]
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    fn leaves<const S: usize>(b: &[u8], at: usize, count: u32) -> [u64; 2] {
        // `count` is at most 16, so 8 * count fits in the 8 bits that `_bzhi_u64` looks at.
        let low = _bzhi_u64(load(b, at), 8 * count);
        if S < 128 {
            return [low, 0];
        }
        let high = _bzhi_u64(load(b, at + 8), 8 * count.saturating_sub(8));
        [low, high]
    }

    /// Moves the sums of the current chunk past rank `rank` (they are at most there), adds
    /// the values of that superblock, and returns its number of documents.
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    pub fn read<const S: usize>(
        s: &mut State,
        t: &Stored,
        rank: usize,
        w: u16,
        acc: &mut Scores,
    ) -> usize {
        let docs = &t.docs[..];
        if !s.ready {
            let leaves = count_range(docs, s.blocks_at + 2, roots_len(s.n, S));
            s.set_parts(docs, S, leaves);
        }
        let (parts, mut before) = (s.parts, s.before);
        let maxima = &t.sbs[s.maxima_at + before.next..=s.maxima_at + rank];
        // There is no branch on the data in this loop: it runs over every occupied superblock
        // between two reads.
        for (i, &max) in (before.next..rank).zip(maxima) {
            let count = root::<S>(docs, parts.roots, i).count_ones();
            let own = leaves::<S>(docs, parts.leaves + before.leaves, count);
            let mut k = own[0].count_ones() as usize;
            if S == 128 {
                k += own[1].count_ones() as usize;
            }
            // One document stores no value: 1 becomes 0, everything else stays.
            k &= !usize::from(k == 1);
            before.leaves += count as usize;
            before.stored += k;
            before.bits += k * usize::from(WIDTHS[usize::from(max)]);
        }

        let max = maxima[maxima.len() - 1];
        let root = root::<S>(docs, parts.roots, rank);
        let count = root.count_ones();
        let at = parts.leaves + before.leaves;
        let mut bitmap = [spread(root & 0xff, load(docs, at)), 0];
        if S == 128 {
            let middle = at + (root & 0xff).count_ones() as usize;
            bitmap[1] = spread(root >> 8, load(docs, middle));
        }
        let k = (bitmap[0].count_ones() + bitmap[1].count_ones()) as usize;
        let found = Found {
            bitmap,
            docs: k,
            max,
            low: 2 * parts.lows + before.stored,
            high: 8 * parts.highs + before.bits,
        };
        before.next = rank + 1;
        before.leaves += count as usize;
        if k == 1 {
            add_single(&found, w, acc);
        } else {
            let width = usize::from(WIDTHS[usize::from(max)]);
            before.stored += k;
            before.bits += k * width;
            add_values::<S>(docs, &found, width, w, acc);
        }
        s.before = before;
        k
    }

    /// The 16 half-bytes from half-byte `at` on, one per byte.
    #[inline]
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    fn low_halves(docs: &[u8], at: usize) -> __m128i {
        // An odd start needs 8.5 bytes. The two loads overlap and agree where they do.
        let shift = 4 * (at % 2);
        let x = load(docs, at / 2) >> shift | load(docs, at / 2 + 1) << (8 - shift);
        let x = _mm_cvtsi64_si128(x as i64);
        let mask = _mm_set1_epi8(15);
        let even = _mm_and_si128(x, mask);
        let odd = _mm_and_si128(_mm_srli_epi16::<4>(x), mask);
        _mm_unpacklo_epi8(even, odd)
    }

    /// The 8 high halves from bit `bit` on, each already in the upper half of its byte.
    /// `mask` has a one for every bit to fill.
    #[inline]
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    fn high_halves(docs: &[u8], bit: usize, mask: u64) -> i64 {
        // 8 of them take at most 32 bits, and a load has at least 57 after the shift.
        _pdep_u64(load(docs, bit / 8) >> (bit % 8), mask) as i64
    }

    /// Adds the values of one superblock with 2 or more documents. The loads stay inside the
    /// level and its 16 bytes of padding: each round of 16 starts at a stored value of the
    /// superblock, and its furthest load starts at most 4 bytes later and takes 8 bytes.
    #[inline]
    #[target_feature(enable = "avx2,bmi2,popcnt")]
    fn add_values<const S: usize>(docs: &[u8], f: &Found, width: usize, w: u16, acc: &mut Scores) {
        // Up to 128 values, and room for the 8-byte loads of `expand`.
        let mut values = [0u8; 128 + 16];
        let mask = 0x1010_1010_1010_1010 * ((1u64 << width) - 1);
        let (mut low, mut high) = (f.low, f.high);
        for out in &mut values.as_chunks_mut::<16>().0[..f.docs.div_ceil(16)] {
            let highs = _mm_set_epi64x(
                high_halves(docs, high + 8 * width, mask),
                high_halves(docs, high, mask),
            );
            let joined = _mm_or_si128(low_halves(docs, low), highs);
            // SAFETY: `out` is 16 bytes; no alignment is needed.
            unsafe { _mm_storeu_si128(out.as_mut_ptr().cast(), joined) };
            low += 16;
            high += 16 * width;
        }
        let mut at = 0;
        let words = acc.as_chunks_mut::<64>().0.iter_mut().zip(f.bitmap);
        for (out, mut word) in words.take(S.div_ceil(64)) {
            if f.docs < S / 8 {
                while word != 0 {
                    let slot = word.trailing_zeros() as usize;
                    bump(&mut out[slot], w, u16::from(values[at]));
                    at += 1;
                    word &= word - 1;
                }
            } else {
                at = expand(&mut out[..S.min(64)], word, &values, at, w);
            }
        }
    }

    #[cfg(test)]
    #[test]
    fn width_table() {
        for max in 0..=255u8 {
            let want = crate::bs1::formats::sb_containers_nibbles::high_width(max);
            assert_eq!(usize::from(WIDTHS[usize::from(max)]), want);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::timed::replay;
    use crate::access::{Occupied, Term};
    use crate::bs1::formats::mask_tree_nibbles::tests::edge_lists;
    use crate::bs1::superblock_maxima;

    #[test]
    fn costs_by_hand() {
        let g = Geometry { docs: 1024, sb: 64 };
        let list = [(5, 3), (70, 9), (71, 20), (600, 200)];
        let index = Occupied::new(g, &list);
        let mut t = Term::new(g, &Reader, &list, &index);
        // Chunk count, one entry, 1 mask for a group of 64, 2 for groups of 8, 3 maxima.
        assert_eq!(t.maxima().bytes, 2 + 11 + 1 + 2 + 3);
        let c = t.query(&[0, 1, 9]).cursor;
        // The same; length field, 3 roots, 3 leaves, 2 low halves, 2 high bits.
        assert_eq!((c.bytes, c.regions), (19 + 2 + 3 + 3 + 1 + 1, 2));
        // The chunk's 3 numbers and maxima; 4 documents, of which 2 have a stored value.
        assert_eq!((c.items.positions, c.items.impacts), (3 + 4, 3 + 2));
        // One entry, 3 roots for the total, 3 superblocks in the sums.
        assert_eq!(c.items.directory, 1 + 3 + 3);
        // Only superblock 0: nothing of the later ones but their roots.
        let c = t.query(&[0]).cursor;
        assert_eq!(c.bytes, 2 + 11 + 3 + 1 + 2 + 3 + 1);
        // An empty superblock of a stored chunk does not touch the document level.
        let c = t.query(&[2]).with_empty;
        assert_eq!((c.bytes, c.regions), (2 + 11 + 3, 1));
    }

    /// Bounds, scores of the selected superblocks and tally of one replay.
    fn run(
        g: Geometry,
        terms: &[(&Stored, u16)],
        selected: &[u32],
        simd: bool,
    ) -> (Vec<u16>, Vec<u16>, Tally) {
        let mut states: Vec<_> = terms.iter().map(|_| Reader::state(g)).collect();
        for s in &mut states {
            // Only ever switches the fast path off.
            s.simd &= simd;
        }
        let mut ub = vec![0; g.superblocks()];
        let (mut scores, mut n) = (Vec::new(), Tally::default());
        replay::<Reader, true>(g, terms, selected, &mut states, &mut ub, &mut n, |acc| {
            scores.extend_from_slice(&acc[..g.sb as usize]);
        });
        (ub, scores, n)
    }

    /// Checks both paths of the timed reader and the counting reader against the postings,
    /// for all superblocks and for some of them.
    fn check(g: Geometry, lists: &[(Vec<Posting>, u16)]) {
        let sb = g.sb as usize;
        let mut ub = vec![0; g.superblocks()];
        let mut scores = vec![0; g.superblocks() * sb];
        for (list, w) in lists {
            for (j, m) in superblock_maxima(list, g.sb) {
                bump(&mut ub[j as usize], *w, u16::from(m));
            }
            for &(d, v) in list {
                bump(&mut scores[d as usize], *w, u16::from(v));
            }
        }
        for step in [1, 3, 101] {
            // The last superblock is always one of them.
            let mut selected: Vec<u32> = (0..g.superblocks() as u32).rev().step_by(step).collect();
            selected.reverse();
            let (mut tally, mut stored) = (Tally::default(), Vec::new());
            for (list, _) in lists {
                let index = Occupied::new(g, list);
                // `Term` panics if the counting reader gives a wrong answer.
                let mut t = Term::new(g, &Reader, list, &index);
                for items in [t.maxima().items, t.query(&selected).with_empty.items] {
                    tally.positions += items.positions;
                    tally.impacts += items.impacts;
                }
                stored.push(Stored::new(t.encoded()));
            }
            let terms: Vec<_> = stored.iter().zip(lists.iter().map(|l| l.1)).collect();
            let own = selected.iter().map(|&j| &scores[j as usize * sb..][..sb]);
            let want = (ub.clone(), own.collect::<Vec<_>>().concat(), tally);
            for simd in [false, true] {
                let got = run(g, &terms, &selected, simd);
                assert!(got == want, "sb {sb}, step {step}, simd {simd}");
            }
        }
    }

    #[test]
    fn all_readers_on_edge_cases() {
        #[cfg(target_arch = "x86_64")]
        if !avx2::available() {
            eprintln!("SKIPPED the fast path: no AVX2 or BMI2");
        }
        for sb in [32, 64, 128] {
            let (docs, lists) = edge_lists(sb);
            for list in lists {
                check(Geometry { docs, sb }, &[(list, 1)]);
            }
        }
    }

    fn value(d: u32) -> u8 {
        (d.wrapping_mul(2_654_435_761) >> 24) as u8 % 255 + 1
    }

    #[test]
    fn full_empty_and_saturating_terms() {
        for sb in [32, 64, 128] {
            // Full chunks have the largest sums; the last superblock is cut short.
            let docs = 2 * 512 * sb + 140 * sb + 3;
            let g = Geometry { docs, sb };
            let list = |step| (0..docs).step_by(step).map(|d| (d, value(d))).collect();
            let high = (0..docs).map(|d| (d, 255 - (d % 7) as u8)).collect();
            check(g, &[(vec![], 5), (high, 1)]);
            check(g, &[(list(1), 200), (list(3), 250), (list(2), 257)]);
            // About one document per superblock, times a weight that saturates.
            let step = sb as usize - 3;
            check(g, &[(list(step), 257), (list(step + 9), 255)]);
        }
    }

    /// Every number of documents, every width, and postings that end the level.
    #[test]
    fn every_count_and_width() {
        for sb in [32, 64, 128] {
            let mut p = Vec::new();
            for j in 0..5 * sb {
                let (k, max) = (j / 5 + 1, [9, 31, 63, 127, 255][j as usize % 5]);
                // Spread over the superblock: 5 is odd, so all the slots differ.
                let mut own: Vec<u32> = (0..k).map(|i| (5 * i + j) % sb).collect();
                own.sort_unstable();
                p.extend(own.iter().map(|x| {
                    let d = j * sb + x;
                    let v = if *x == own[0] {
                        max
                    } else {
                        value(d) % max + 1
                    };
                    (d, v)
                }));
                if j % 7 == 0 {
                    let docs = (j + 1) * sb;
                    check(Geometry { docs, sb }, &[(p.clone(), 3)]);
                }
            }
            let docs = 5 * sb * sb;
            check(Geometry { docs, sb }, &[(p, 3)]);
        }
    }

    /// Reading a superblock again, or an earlier one, starts the sums anew.
    #[test]
    fn reads_out_of_order() {
        let g = Geometry { docs: 6400, sb: 64 };
        let list: Vec<Posting> = (0..6400).step_by(5).map(|d| (d, value(d))).collect();
        let t = Stored::new(&Reader.format().encode(g.docs, g.sb, &list));
        for simd in [false, true] {
            let mut s = Reader::state(g);
            s.simd &= simd;
            for j in [50, 50, 3, 99, 0] {
                let mut acc = [0; 128];
                Reader::read::<false>(&t, g, &mut s, j, 1, &mut acc, &mut Tally::default());
                let mut want = [0; 128];
                for &(d, v) in list.iter().filter(|p| p.0 / 64 == j) {
                    want[d as usize % 64] = u16::from(v);
                }
                assert_eq!(acc, want);
            }
        }
    }
}
