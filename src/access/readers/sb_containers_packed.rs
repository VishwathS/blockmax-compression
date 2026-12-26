//! Readers of `sb_containers_packed`: as in `sb_containers`, with values packed at the width
//! of their superblock's maximum.

use super::sb_containers;
use crate::access::probe::{Level, Probe};
use crate::access::timed::{PAD, Scores, Stored, Tally, Timed, bump, load};
use crate::access::{Cursor, Geometry, Layout};
use crate::bs1::formats::bic_pfor32_sbd_dir::word;
use crate::bs1::formats::sb_containers::{ENTRY, push_postings};
use crate::bs1::formats::sb_containers_packed::{unpack, width};
use crate::bs1::{Bs1Format, Posting, formats};
use Level::{Documents, Superblocks};

/// On entering a chunk of 256 superblocks, its numbers, maxima and counts give the place of
/// every container and value run. Later reads in it touch only a container and its values.
pub struct Reader;

struct Chunk {
    number: u32,
    locals: Vec<u8>,
    maxima: Vec<u8>,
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
            let (locals, at) = chunk_numbers(p, word(e, 3) as usize, n);
            // The maxima give the widths, the counts the lengths. Every count is needed to
            // find where the values start.
            let maxima = p.get(Superblocks, at..at + n).to_vec();
            let counts = p.get(Superblocks, at + n..at + 2 * n).to_vec();
            p.items.positions += n as u64;
            p.items.impacts += n as u64;
            p.items.directory += n as u64;
            self.chunk = Some(Chunk {
                number,
                locals,
                maxima,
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
        let values_at = c.blocks_at + c.counts.iter().map(size).sum::<usize>();
        // Bits of the values of the earlier superblocks.
        let earlier = c.counts[..rank].iter().zip(&c.maxima);
        let bit = 8 * values_at + earlier.map(|(c, &m)| docs(c) * width(m)).sum::<usize>();
        let w = width(c.maxima[rank]);
        let container = p.get(Documents, at..at + size(&c.counts[rank]));
        let packed = p.get(Documents, bit / 8..(bit + k * w).div_ceil(8));
        p.items.positions += k as u64;
        p.items.impacts += k as u64;
        let values = unpack(packed, bit % 8, w, k);
        push_postings(out, j * self.g.sb, self.g.sb, container, &values);
    }
    fn forget(&mut self) {
        self.entries = None;
        self.chunk = None;
        self.absent = None;
    }
}

impl Layout for Reader {
    fn format(&self) -> &'static dyn Bs1Format {
        &formats::sb_containers_packed::SbContainersPacked
    }
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
        // The superblock level is the one of `sb_containers`; that reader touches nothing else.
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

/// Where one superblock's container and values are. 8 bytes, so a read needs one of them.
#[derive(Clone, Copy, Default)]
struct Run {
    /// First bit of the values, from the start of the chunk's bit stream.
    bit: u32,
    /// Start of the container, from the start of the chunk's body (at most 256 * 16).
    container: u16,
    /// Postings - 1.
    count: u8,
    width: u8,
}

pub struct ChunkState {
    entries: usize,
    /// Chunk number the fields below describe, and whether the term has it.
    number: u32,
    present: bool,
    occupied: [u64; 4],
    ranks: [u16; 4],
    /// Start of the chunk's containers and of its bit stream, in bytes.
    containers_at: usize,
    values_at: usize,
    /// By rank.
    runs: [Run; 256],
    /// State of the `sb_containers` reader, which does the maxima.
    maxima: sb_containers::ChunkState,
}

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
        let (maxima, counts) = b[maxima..maxima + 2 * n].split_at(n);
        let (mut container, mut bit) = (0, 0);
        for ((run, &m), &count) in self.runs.iter_mut().zip(maxima).zip(counts) {
            let width = width(m) as u8;
            *run = Run {
                bit,
                container: container as u16,
                count,
                width,
            };
            let k = u32::from(count) + 1;
            container += k.min(sb as u32 / 8);
            bit += k * u32::from(width);
        }
        self.containers_at = word(b, at + 7) as usize;
        // The values start where the containers end.
        self.values_at = self.containers_at + container as usize;
    }
}

/// Values per 8-byte load: a load has at least 57 usable bits after the shift.
const PER_LOAD: usize = 7;

/// The values of one superblock, one after the other.
struct Values<'a> {
    bytes: &'a [u8],
    /// Position of the current load.
    bit: usize,
    width: usize,
    mask: u64,
    /// The values not yet taken from the current load, and how many they are.
    word: u64,
    left: usize,
}

impl<'a> Values<'a> {
    #[inline(always)]
    fn new(bytes: &'a [u8], bit: usize, width: usize) -> Self {
        Self {
            bytes,
            bit,
            width,
            mask: (1 << width) - 1,
            word: load(bytes, bit / 8) >> (bit % 8),
            left: PER_LOAD,
        }
    }
    /// The next value. Must not be called more often than there are values, so that every
    /// load starts inside the level.
    #[inline(always)]
    fn next(&mut self) -> u16 {
        if self.left == 0 {
            self.bit += PER_LOAD * self.width;
            self.word = load(self.bytes, self.bit / 8) >> (self.bit % 8);
            self.left = PER_LOAD;
        }
        let v = self.word & self.mask;
        self.word >>= self.width;
        self.left -= 1;
        v as u16
    }
}

impl Timed for Reader {
    type State = ChunkState;
    const NAME: &'static str = "sb_containers_packed";
    fn state(g: Geometry) -> ChunkState {
        ChunkState {
            entries: usize::MAX,
            number: u32::MAX,
            present: false,
            occupied: [0; 4],
            ranks: [0; 4],
            containers_at: 0,
            values_at: 0,
            runs: [Run::default(); 256],
            maxima: sb_containers::Reader::state(g),
        }
    }
    fn reset(s: &mut ChunkState) {
        s.entries = usize::MAX;
        s.number = u32::MAX;
        sb_containers::Reader::reset(&mut s.maxima);
    }
    fn maxima<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut ChunkState,
        w: u16,
        ub: &mut [u16],
        tally: &mut Tally,
    ) {
        sb_containers::Reader::maxima::<C>(t, g, &mut s.maxima, w, ub, tally);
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
            tally.impacts += k as u64;
        }
        let at = s.containers_at + usize::from(run.container);
        let first = 8 * s.values_at + run.bit as usize;
        let mut values = Values::new(&t.docs, first, usize::from(run.width));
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
    use crate::bs1::formats::sb_containers_packed::tests::edge_lists;
    use crate::bs1::superblock_maxima;

    #[test]
    fn costs_by_hand() {
        let g = Geometry { docs: 1024, sb: 64 };
        let list = [(5, 3), (70, 9), (600, 200)];
        let index = Occupied::new(g, &list);
        let mut t = Term::new(g, &Reader, &list, &index);
        // Chunk count, one entry, 3 numbers, 3 maxima.
        assert_eq!(t.maxima().bytes, 2 + 11 + 3 + 3);
        let c = t.query(&[0, 1, 9]).cursor;
        // The same and 3 counts; 3 one-byte containers; 2 + 4 + 8 bits of values.
        assert_eq!((c.bytes, c.regions), (2 + 11 + 3 + 3 + 3 + 3 + 2, 2));
        assert_eq!((c.items.positions, c.items.impacts), (3 + 3, 3 + 3));
        assert_eq!(c.items.directory, 1 + 3);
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
