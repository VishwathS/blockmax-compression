//! Readers of `sb_containers_res`: as in `sb_containers_packed`, with values stored as
//! residuals from the superblock's maximum, at widths stored in the document level.
//!
//! The superblock level has the bytes of `sb_containers`, so the maxima are read by the
//! readers that already exist for it: the counting one of `sb_containers` and the timed
//! (AVX2) one of `sb_containers_simd`. The document reader is scalar.

use super::{sb_containers, sb_containers_simd};
use crate::access::probe::{Level, Probe};
use crate::access::timed::{PAD, Scores, Stored, Tally, Timed, bump, load};
use crate::access::{Cursor, Geometry, Layout};
use crate::bs1::formats::bic_pfor32_sbd_dir::word;
use crate::bs1::formats::sb_containers::{ENTRY, container_len, push_postings};
use crate::bs1::formats::sb_containers_res::{sizes, values, widths};
use crate::bs1::{Bs1Format, Posting, formats};
use Level::{Documents, Superblocks};

/// On entering a chunk of 256 superblocks, its numbers, maxima, counts and widths give the
/// place of every container and run of residuals. Later reads in it touch only a container
/// and its residuals, or only a container if the superblock has one document.
pub struct Reader;

struct Chunk {
    number: u32,
    locals: Vec<u8>,
    maxima: Vec<u8>,
    counts: Vec<u8>,
    widths: Vec<usize>,
    containers_at: usize,
    stream_at: usize,
}

struct ContainerCursor {
    g: Geometry,
    entries: Option<usize>,
    chunk: Option<Chunk>,
    /// Chunk number known to be absent.
    absent: Option<u32>,
}

/// Superblock numbers of a chunk with `n` of them whose body starts at `at`, and their end.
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
        let sb = self.g.sb;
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
            let (locals, at) = chunk_numbers(p, word(e, 3) as usize, n);
            let maxima = p.get(Superblocks, at..at + n).to_vec();
            let counts = p.get(Superblocks, at + n..at + 2 * n).to_vec();
            let containers_at = word(e, 7) as usize;
            // The widths follow the containers, and the residuals follow the widths.
            let (containers, stored) = sizes(&counts, sb);
            let widths_at = containers_at + containers;
            let stream_at = widths_at + stored.div_ceil(2);
            let widths = widths(&counts, p.get(Documents, widths_at..stream_at));
            p.items.positions += n as u64;
            p.items.impacts += n as u64;
            p.items.directory += (n + stored) as u64;
            self.chunk = Some(Chunk {
                number,
                locals,
                maxima,
                counts,
                widths,
                containers_at,
                stream_at,
            });
        }
        let c = self.chunk.as_ref().unwrap();
        let Ok(rank) = c.locals.binary_search(&((j % 256) as u8)) else {
            return;
        };
        let docs = |c: &u8| usize::from(*c) + 1;
        let k = docs(&c.counts[rank]);
        let at = c.containers_at + sizes(&c.counts[..rank], sb).0;
        let container = p.get(Documents, at..at + container_len(k, sb));
        p.items.positions += k as u64;
        let w = c.widths[rank];
        // One document has no residual to decode: its value is the maximum.
        if k > 1 {
            p.items.impacts += k as u64;
        }
        // Nothing is stored for one document, nor for equal values.
        let (mut packed, mut bit) = (&[][..], 0);
        if w > 0 {
            // Bits of the residuals of the earlier superblocks.
            let earlier = c.counts[..rank].iter().zip(&c.widths);
            bit = 8 * c.stream_at + earlier.map(|(c, &w)| docs(c) * w).sum::<usize>();
            packed = p.get(Documents, bit / 8..(bit + k * w).div_ceil(8));
        }
        let values = values(c.maxima[rank], packed, bit % 8, w, k);
        push_postings(out, j * sb, sb, container, &values);
    }
    fn forget(&mut self) {
        self.entries = None;
        self.chunk = None;
        self.absent = None;
    }
}

impl Layout for Reader {
    fn format(&self) -> &'static dyn Bs1Format {
        &formats::sb_containers_res::SbContainersRes
    }
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
        sb_containers::Reader.read_maxima(g, p)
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

// ---------------- the timed reader: the same steps without logging ----------------

/// Where one superblock's container and residuals are, and its maximum. 8 bytes, so a read
/// needs one of them.
#[derive(Clone, Copy, Default)]
struct Run {
    /// 16 * (first bit of the residuals, from the start of the chunk's bit stream) + width.
    /// A chunk has at most 256 * 128 * 8 bits, so this fits easily.
    bit_and_width: u32,
    /// Start of the container, from the start of the chunk's body (at most 256 * 16).
    container: u16,
    /// Postings - 1.
    count: u8,
    max: u8,
}

pub struct State {
    entries: usize,
    /// Chunk number the fields below describe, and whether the term has it.
    number: u32,
    present: bool,
    occupied: [u64; 4],
    ranks: [u16; 4],
    /// Start of the chunk's containers and of its bit stream, in bytes.
    containers_at: usize,
    stream_at: usize,
    /// By rank.
    runs: [Run; 256],
    /// State of the `sb_containers_simd` reader, which does the maxima.
    maxima: sb_containers_simd::State,
}

impl State {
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
        let (maxima, counts) = b[maxima..maxima + 2 * n].split_at(n);
        let size = |count: u8| (u32::from(count) + 1).min(sb as u32 / 8);
        // The widths start where the containers end, so the containers are summed first.
        self.containers_at = word(b, at + 7) as usize;
        let containers: u32 = counts.iter().map(|&c| size(c)).sum();
        let widths = &t.docs[self.containers_at + containers as usize..];
        let (mut container, mut bit, mut stored) = (0, 0, 0);
        for ((run, &max), &count) in self.runs.iter_mut().zip(maxima).zip(counts) {
            // No branch on the count, which is hard to predict: a superblock with one
            // document looks at the next width too, but multiplies it by 0. After the last
            // width that may be a byte of the stream or of the padding.
            let many = usize::from(count > 0);
            let width = u32::from(widths[stored / 2] >> (4 * (stored % 2)) & 15) * many as u32;
            stored += many;
            *run = Run {
                bit_and_width: bit << 4 | width,
                container: container as u16,
                count,
                max,
            };
            container += size(count);
            bit += (u32::from(count) + 1) * width;
        }
        self.stream_at = self.containers_at + containers as usize + stored.div_ceil(2);
    }
}

/// Residuals per 8-byte load: a load has at least 57 usable bits after the shift.
const PER_LOAD: usize = 7;

/// The values of one superblock, one after the other (as in `sb_containers_packed`, plus the
/// subtraction from the maximum).
struct Values<'a> {
    bytes: &'a [u8],
    /// Position of the current load.
    bit: usize,
    width: usize,
    mask: u64,
    max: u16,
    /// The residuals not yet taken from the current load, and how many they are.
    word: u64,
    left: usize,
}

impl<'a> Values<'a> {
    #[inline(always)]
    fn new(bytes: &'a [u8], bit: usize, width: usize, max: u8) -> Self {
        Self {
            bytes,
            bit,
            width,
            mask: (1 << width) - 1,
            max: u16::from(max),
            word: load(bytes, bit / 8) >> (bit % 8),
            left: PER_LOAD,
        }
    }
    /// The next value. Must not be called more often than there are values, so that every
    /// load starts at most at the end of the level.
    #[inline(always)]
    fn next(&mut self) -> u16 {
        if self.left == 0 {
            self.bit += PER_LOAD * self.width;
            self.word = load(self.bytes, self.bit / 8) >> (self.bit % 8);
            self.left = PER_LOAD;
        }
        let r = self.word & self.mask;
        self.word >>= self.width;
        self.left -= 1;
        self.max - r as u16
    }
}

impl Timed for Reader {
    type State = State;
    const NAME: &'static str = "sb_containers_res";
    fn state(g: Geometry) -> State {
        State {
            entries: usize::MAX,
            number: u32::MAX,
            present: false,
            occupied: [0; 4],
            ranks: [0; 4],
            containers_at: 0,
            stream_at: 0,
            runs: [Run::default(); 256],
            maxima: sb_containers_simd::Reader::state(g),
        }
    }
    fn reset(s: &mut State) {
        s.entries = usize::MAX;
        s.number = u32::MAX;
        sb_containers_simd::Reader::reset(&mut s.maxima);
    }
    fn maxima<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut State,
        w: u16,
        ub: &mut [u16],
        tally: &mut Tally,
    ) {
        sb_containers_simd::Reader::maxima::<C>(t, g, &mut s.maxima, w, ub, tally);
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
        let sb = g.sb as usize;
        if s.number != j / 256 {
            if t.sbs.len() == PAD {
                return;
            }
            s.load(t, j / 256, sb);
            if C && s.present {
                // The chunk's superblock numbers and maxima.
                let n: u32 = s.occupied.iter().map(|o| o.count_ones()).sum();
                tally.positions += u64::from(n);
                tally.impacts += u64::from(n);
            }
        }
        let (i, bit) = (j as usize % 256 / 64, j % 64);
        if !s.present || s.occupied[i] >> bit & 1 == 0 {
            return;
        }
        let below = s.occupied[i] & ((1 << bit) - 1);
        let rank = usize::from(s.ranks[i]) + below.count_ones() as usize;
        let run = s.runs[rank];
        let k = usize::from(run.count) + 1;
        if C {
            tally.positions += k as u64;
            tally.impacts += if k > 1 { k as u64 } else { 0 };
        }
        let at = s.containers_at + usize::from(run.container);
        if k == 1 {
            // One offset byte (sb / 8 is at least 4), and the value is the maximum.
            let x = usize::from(t.docs[at]);
            bump(&mut acc[x % 128], w, u16::from(run.max));
            return;
        }
        let first = 8 * s.stream_at + (run.bit_and_width >> 4) as usize;
        let width = (run.bit_and_width & 15) as usize;
        let mut values = Values::new(&t.docs, first, width, run.max);
        if k < sb / 8 {
            for &x in &t.docs[at..at + k] {
                bump(&mut acc[usize::from(x) % 128], w, values.next());
            }
        } else {
            for i in 0..sb.div_ceil(64) {
                let mut set = load(&t.docs, at + 8 * i);
                if sb == 32 {
                    set &= 0xffff_ffff;
                }
                while set != 0 {
                    let x = 64 * i + set.trailing_zeros() as usize;
                    set &= set - 1;
                    bump(&mut acc[x % 128], w, values.next());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::timed::replay;
    use crate::access::{Occupied, Term};
    use crate::bs1::formats::sb_containers_res::tests::edge_lists;
    use crate::bs1::superblock_maxima;

    #[test]
    fn costs_by_hand() {
        let g = Geometry { docs: 1024, sb: 64 };
        let list = [(5, 3), (6, 9), (70, 9), (600, 200)];
        let index = Occupied::new(g, &list);
        let mut t = Term::new(g, &Reader, &list, &index);
        // Chunk count, one entry, 3 numbers, 3 maxima.
        assert_eq!(t.maxima().bytes, 2 + 11 + 3 + 3);
        let c = t.query(&[0, 1, 9]).cursor;
        // The same and 3 counts; containers of 2, 1 and 1 bytes; 1 width; 2 * 3 bits.
        assert_eq!((c.bytes, c.regions), (2 + 11 + 3 + 3 + 3 + 4 + 1 + 1, 2));
        // The chunk's 3 numbers and maxima; 4 documents, of which 2 have a residual.
        assert_eq!((c.items.positions, c.items.impacts), (3 + 4, 3 + 2));
        // One entry, 3 counts, 1 width.
        assert_eq!(c.items.directory, 1 + 3 + 1);
    }

    #[test]
    fn both_readers_on_edge_cases() {
        for sb in [32, 64, 128] {
            let (docs, lists) = edge_lists(sb);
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
