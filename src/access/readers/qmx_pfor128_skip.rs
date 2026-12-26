//! Readers of `qmx_pfor128_skip`: blocks of 128 postings with QMX-style gaps and patched
//! values, found through skip entries.
//!
//! The steps are those of the `pfor128_skip` readers; only the skip entry (9 bytes) and the
//! decoding of the gaps differ. The counting reader uses the scalar gap decoder, the timed
//! reader the vector one if the CPU has AVX2.

use bitpacking::{BitPacker, BitPacker4x};

use super::{sb_containers, sb_containers_simd};
use crate::access::probe::{Level, Probe};
use crate::access::timed::{PAD, Scores, Stored, Tally, Timed, bump, load};
use crate::access::{Cursor, Geometry, Layout};
use crate::bs1::formats::bic_pfor32_sbd_dir::word;
use crate::bs1::formats::bp128_skip::{BLOCK, HEADER, block_len, find_block};
use crate::bs1::formats::pfor128_skip::SPARE;
use crate::bs1::formats::qmx_pfor128_skip::{GapDecoder, ROOM, SKIP, Skip, unpack_block};
use crate::bs1::formats::sb_containers::ENTRY;
use crate::bs1::{Bs1Format, Posting, formats};
use Level::{Documents, Superblocks};

/// The chunk entry and the superblock's bit stop the reads of empty superblocks. Otherwise the
/// skip entries lead to the block, which is decoded whole and kept for the next reads.
pub struct Reader;

/// The last decoded block of a term.
struct Block {
    packer: BitPacker4x,
    decoder: GapDecoder,
    /// `usize::MAX` if there is none.
    number: usize,
    /// The lowest document it could hold (see `unpack_block`), and its last document.
    from: u32,
    last: u32,
    len: usize,
    /// Only the first `len` are documents; the gap decoder needs the room after them.
    docs: [u32; ROOM],
    values: [u32; BLOCK],
}

impl Block {
    fn none(decoder: GapDecoder) -> Self {
        Self {
            packer: BitPacker4x::new(),
            decoder,
            number: usize::MAX,
            from: 0,
            last: 0,
            len: 0,
            docs: [0; ROOM],
            values: [0; BLOCK],
        }
    }

    /// Where to start searching for the first block that reaches document `start`, or `None`
    /// if this is that block. `first` is the block named by the chunk entry.
    #[inline(always)]
    fn search_from(&self, start: u32, first: usize) -> Option<usize> {
        if self.number == usize::MAX || self.from > start {
            Some(first)
        } else if self.last < start {
            Some(first.max(self.number + 1))
        } else {
            None
        }
    }

    /// `bytes` is the payload followed by [`SPARE`] bytes of any content.
    #[inline(always)]
    fn fill(&mut self, number: usize, skip: &Skip, from: u32, len: usize, bytes: &[u8]) {
        let (docs, values) = (&mut self.docs, &mut self.values);
        unpack_block(
            self.packer,
            self.decoder,
            bytes,
            skip,
            from,
            len,
            docs,
            values,
        );
        self.number = number;
        self.from = from;
        self.last = skip.last;
        self.len = len;
    }

    /// The postings with `start <= document < end`.
    #[inline(always)]
    fn inside(&self, start: u32, end: u32) -> impl Iterator<Item = (u32, u32)> + '_ {
        let docs = &self.docs[..self.len];
        let at = docs.partition_point(|&d| d < start);
        let own = docs[at..].iter().zip(&self.values[at..]);
        own.map(|(&d, &v)| (d, v)).take_while(move |x| x.0 < end)
    }

    /// Whether the next of `blocks` blocks may hold documents below `end` too.
    #[inline(always)]
    fn continues(&self, end: u32, blocks: usize) -> bool {
        self.last + 1 < end && self.number + 1 < blocks
    }
}

struct Chunk {
    number: u32,
    locals: Vec<u8>,
    first_block: usize,
}

struct SkipCursor {
    g: Geometry,
    entries: Option<usize>,
    chunk: Option<Chunk>,
    /// Chunk number known to be absent.
    absent: Option<u32>,
    /// Postings of the term.
    count: Option<usize>,
    block: Block,
}

impl SkipCursor {
    /// Makes `chunk` or `absent` describe chunk `number`.
    fn enter(&mut self, p: &mut Probe, number: u32) {
        let entries = *self.entries.get_or_insert_with(|| {
            let count = p.get(Superblocks, 0..2);
            usize::from(u16::from_le_bytes([count[0], count[1]]))
        });
        let (mut lo, mut hi) = (0, entries);
        let at = loop {
            if lo == hi {
                self.absent = Some(number);
                return;
            }
            let mid = (lo + hi) / 2;
            let at = 2 + ENTRY * mid;
            let e = p.get(Superblocks, at..at + 2);
            p.items.directory += 1;
            match u32::from(u16::from_le_bytes([e[0], e[1]])).cmp(&number) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => break at,
            }
        };
        let e = p.get(Superblocks, at..at + ENTRY);
        let (n, body) = (usize::from(e[2]) + 1, word(e, 3) as usize);
        let numbers = p.get(Superblocks, body..body + n.min(32));
        p.items.positions += n as u64;
        let locals = if n < 32 {
            numbers.to_vec()
        } else {
            let set = |i: &u8| numbers[usize::from(*i) / 8] >> (i % 8) & 1 == 1;
            (0..=255).filter(set).collect()
        };
        self.chunk = Some(Chunk {
            number,
            locals,
            first_block: word(e, 7) as usize,
        });
    }

    fn decode(&mut self, p: &mut Probe, number: usize, count: usize) {
        let at = HEADER + SKIP * number;
        let mut from = 0;
        if number > 0 {
            from = p.u32(Documents, at - SKIP) + 1;
            p.items.directory += 1;
        }
        let skip = Skip::parse(p.get(Documents, at..at + SKIP));
        p.items.directory += 1;
        // The payload ends where the next one starts.
        let end = if number + 1 < count.div_ceil(BLOCK) {
            p.items.directory += 1;
            p.u32(Documents, at + SKIP + 4) as usize
        } else {
            p.len(Documents)
        };
        let len = block_len(count, number);
        let payload = p.get(Documents, skip.payload..end);
        p.items.positions += len as u64;
        p.items.impacts += len as u64;
        // A copy, so that the loads past the payload see zeros and no stored byte.
        let padded = [payload, &[0; SPARE]].concat();
        self.block.fill(number, &skip, from, len, &padded);
    }
}

impl Cursor for SkipCursor {
    fn read(&mut self, p: &mut Probe, j: u32, out: &mut Vec<Posting>) {
        let number = j / 256;
        if p.len(Superblocks) == 0 || self.absent == Some(number) {
            return;
        }
        if self.chunk.as_ref().is_none_or(|c| c.number != number) {
            self.enter(p, number);
        }
        let Some(chunk) = self.chunk.as_ref().filter(|c| c.number == number) else {
            return;
        };
        if chunk.locals.binary_search(&((j % 256) as u8)).is_err() {
            return;
        }
        let first_block = chunk.first_block;
        let count = *self
            .count
            .get_or_insert_with(|| p.u32(Documents, 0) as usize);
        let blocks = count.div_ceil(BLOCK);
        let (start, end) = (j * self.g.sb, (j + 1) * self.g.sb);
        if let Some(lo) = self.block.search_from(start, first_block) {
            let found = find_block(lo, blocks, start, |i| {
                p.items.directory += 1;
                p.u32(Documents, HEADER + SKIP * i)
            });
            self.decode(p, found, count);
        }
        loop {
            out.extend(self.block.inside(start, end).map(|(d, v)| (d, v as u8)));
            if !self.block.continues(end, blocks) {
                break;
            }
            self.decode(p, self.block.number + 1, count);
        }
    }
    fn forget(&mut self) {
        self.entries = None;
        self.chunk = None;
        self.absent = None;
        self.count = None;
        self.block.number = usize::MAX;
    }
}

impl Layout for Reader {
    fn format(&self) -> &'static dyn Bs1Format {
        &formats::qmx_pfor128_skip::QmxPfor128Skip
    }
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
        // Chunk count, entries, numbers and maxima are placed as in `sb_containers`, and that
        // reader touches neither the counts nor the last field of an entry.
        sb_containers::Reader.read_maxima(g, p)
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        Box::new(SkipCursor {
            g,
            entries: None,
            chunk: None,
            absent: None,
            count: None,
            block: Block::none(GapDecoder::scalar()),
        })
    }
}

// ---------------- the timed reader: the same steps without logging ----------------

pub struct State {
    entries: usize,
    /// Chunk number the next two fields describe.
    number: u32,
    /// All zero if the term does not have the chunk.
    occupied: [u64; 4],
    first_block: usize,
    /// Postings of the term; 0 if not read yet.
    count: usize,
    block: Block,
    /// State of the `sb_containers_simd` reader, which does the maxima.
    maxima: sb_containers_simd::State,
}

impl State {
    fn enter<const C: bool>(&mut self, t: &Stored, number: u32, tally: &mut Tally) {
        self.number = number;
        self.occupied = [0; 4];
        let b = &t.sbs[..];
        if b.len() == PAD {
            return;
        }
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
        let (n, body) = (usize::from(b[at + 2]) + 1, word(b, at + 3) as usize);
        if C {
            tally.positions += n as u64;
        }
        if n < 32 {
            for &l in &b[body..body + n] {
                self.occupied[usize::from(l) / 64] |= 1 << (l % 64);
            }
        } else {
            for (i, o) in self.occupied.iter_mut().enumerate() {
                *o = load(b, body + 8 * i);
            }
        }
        self.first_block = word(b, at + 7) as usize;
    }

    fn decode<const C: bool>(&mut self, t: &Stored, number: usize, tally: &mut Tally) {
        let b = &t.docs[..];
        let at = HEADER + SKIP * number;
        let from = if number == 0 {
            0
        } else {
            word(b, at - SKIP) + 1
        };
        let skip = Skip::parse(&b[at..at + SKIP]);
        let end = if number + 1 < self.count.div_ceil(BLOCK) {
            word(b, at + SKIP + 4) as usize
        } else {
            b.len() - PAD
        };
        let len = block_len(self.count, number);
        if C {
            tally.positions += len as u64;
            tally.impacts += len as u64;
        }
        // The spare bytes are the next payload or the padding. They are never used.
        let bytes = &b[skip.payload..end + SPARE];
        self.block.fill(number, &skip, from, len, bytes);
    }
}

impl Timed for Reader {
    type State = State;
    const NAME: &'static str = "qmx_pfor128_skip";
    fn state(g: Geometry) -> State {
        State {
            entries: usize::MAX,
            number: u32::MAX,
            occupied: [0; 4],
            first_block: 0,
            count: 0,
            block: Block::none(GapDecoder::best()),
            maxima: sb_containers_simd::Reader::state(g),
        }
    }
    fn reset(s: &mut State) {
        s.entries = usize::MAX;
        s.number = u32::MAX;
        s.count = 0;
        s.block.number = usize::MAX;
        sb_containers_simd::Reader::reset(&mut s.maxima);
    }
    /// The pass of `sb_containers_simd`, unchanged, as in the `pfor128_skip` reader: the
    /// superblock level is the same, byte for byte.
    fn maxima<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut State,
        w: u16,
        ub: &mut [u16],
        n: &mut Tally,
    ) {
        sb_containers_simd::Reader::maxima::<C>(t, g, &mut s.maxima, w, ub, n);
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
        if s.number != j / 256 {
            s.enter::<C>(t, j / 256, tally);
        }
        // Empty superblocks stop here.
        if s.occupied[j as usize % 256 / 64] >> (j % 64) & 1 == 0 {
            return;
        }
        if s.count == 0 {
            s.count = word(&t.docs, 0) as usize;
        }
        let blocks = s.count.div_ceil(BLOCK);
        let (start, end) = (j * g.sb, (j + 1) * g.sb);
        if let Some(lo) = s.block.search_from(start, s.first_block) {
            let found = find_block(lo, blocks, start, |i| word(&t.docs, HEADER + SKIP * i));
            s.decode::<C>(t, found, tally);
        }
        loop {
            for (d, v) in s.block.inside(start, end) {
                bump(&mut acc[(d - start) as usize % 128], w, v as u16);
            }
            if !s.block.continues(end, blocks) {
                break;
            }
            s.decode::<C>(t, s.block.number + 1, tally);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::timed::replay;
    use crate::access::{Occupied, Term};
    use crate::bs1::formats::pfor128_skip::tests::edge_lists;
    use crate::bs1::superblock_maxima;

    #[test]
    fn costs_by_hand() {
        let g = Geometry { docs: 1024, sb: 64 };
        let list = [(5, 3), (70, 9), (600, 200)];
        let index = Occupied::new(g, &list);
        let mut t = Term::new(g, &Reader, &list, &index);
        // Chunk count, one entry, 3 numbers, 3 maxima.
        assert_eq!(t.maxima().bytes, 2 + 11 + 3 + 3);
        let q = t.query(&[0, 1, 2, 9]);
        // The same without maxima; posting count, skip entry, 3 values, one selector, and one
        // word whose last item (529, in lane 2) ends in byte 10.
        let c = q.cursor;
        assert_eq!((c.bytes, c.regions), (2 + 11 + 3 + 4 + 9 + 3 + 1 + 10, 2));
        // The block is decoded once for the three reads.
        assert_eq!((c.items.positions, c.items.impacts), (3 + 3, 3));
        // Chunk entry; skip entry in the search and for the decode.
        assert_eq!(c.items.directory, 1 + 1 + 1);
        // The empty superblock 2 costs nothing.
        assert_eq!(q.with_empty, c);
    }

    #[test]
    fn a_superblock_over_a_block_boundary_decodes_both_blocks_once() {
        // Blocks end at documents 1127, 1255 and 1299.
        let list: Vec<Posting> = (1000..1300).map(|d| (d, 7)).collect();
        for sb in [32, 64, 128] {
            let g = Geometry { docs: 2000, sb };
            let index = Occupied::new(g, &list);
            let mut t = Term::new(g, &Reader, &list, &index);
            let j = 1128 / sb;
            assert_eq!(t.query(&[j]).cursor.items.impacts, 128 + 128);
            // The next superblock starts in the second block, which is kept.
            let two = t.query(&[j, j + 1]).cursor.items.impacts;
            let third = if (j + 2) * sb > 1256 { 44 } else { 0 };
            assert_eq!(two, 128 + 128 + third);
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
