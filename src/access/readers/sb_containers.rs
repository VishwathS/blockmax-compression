//! Readers of `sb_containers`: containers per superblock, found through 256-superblock chunks.

use crate::access::probe::{Level, Probe};
use crate::access::timed::{PAD, Scores, Stored, Tally, Timed, bump, load};
use crate::access::{Cursor, Geometry, Layout};
use crate::bs1::formats::bic_pfor32_sbd_dir::word;
use crate::bs1::{Bs1Format, Posting, formats};
use Level::{Documents, Superblocks};

/// Containers per superblock. The cursor keeps the current chunk's superblock numbers and
/// counts (256 superblocks), so later reads in it touch only a container and its values.
pub struct Reader;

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

impl Layout for Reader {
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

// ---------------- the timed reader: the same steps without logging ----------------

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

impl Timed for Reader {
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
