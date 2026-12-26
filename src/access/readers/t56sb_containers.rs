//! Readers of `t56sb_containers`: maxima as in `t56_fdir`, containers found through one
//! locator per chunk of 256 superblocks.

use super::t56_fdir;
use crate::access::probe::{Level, Probe};
use crate::access::timed::{PAD, Scores, Stored, Tally, Timed, as_words, bump, load};
use crate::access::{Cursor, Geometry, Layout};
use crate::bs1::formats::bic_pfor32_sbd_dir::word;
use crate::bs1::formats::t56_bitmap::decode_group;
use crate::bs1::{Bs1Format, Posting, formats};
use crate::simdbp::Kernel;
use Level::{Documents, Superblocks};

/// On entering a chunk, its T56 group gives the occupied superblocks and its count bytes give
/// the place of every container. Later reads in it touch only a container and its values.
pub struct Reader;

/// Superblocks per chunk, and maxima per T56 group.
const CHUNK: usize = 256;
const T56_HEADER: usize = 16;
/// One T56 directory record per 32 groups.
const RECORD: usize = 100;

/// Start of the T56 payloads of the superblock level.
fn payload_start(g: Geometry) -> usize {
    T56_HEADER + RECORD * g.superblocks().div_ceil(CHUNK).div_ceil(32)
}

struct Chunk {
    /// Occupied superblocks inside the chunk, with their maxima.
    occupied: Vec<Posting>,
    counts: Vec<u8>,
    containers_at: usize,
}

struct ContainerCursor {
    g: Geometry,
    /// Number of the current chunk, and its contents unless it is empty.
    chunk: Option<(u32, Option<Chunk>)>,
}

fn load_chunk(p: &mut Probe, g: Geometry, number: usize) -> Option<Chunk> {
    let body = p.u32(Documents, 4 * number) as usize;
    p.items.directory += 1;
    if body == 0 {
        return None;
    }
    let (record, slot) = (T56_HEADER + RECORD * (number / 32), number % 32);
    let base = p.u32(Superblocks, record) as usize;
    let kind = p.get(Superblocks, record + 4 + slot..record + 5 + slot)[0];
    let at = record + 36 + 2 * slot;
    let offset = p.get(Superblocks, at..at + 2);
    let offset = usize::from(u16::from_le_bytes([offset[0], offset[1]]));
    p.items.directory += 1;
    let at = payload_start(g) + 2 * (base + offset);
    let len = if kind > 8 {
        p.items.positions += u64::from(kind - 8);
        p.items.impacts += u64::from(kind - 8);
        2 * usize::from(kind - 8)
    } else {
        p.items.impacts += CHUNK as u64;
        32 * usize::from(kind)
    };
    let data = p.get(Superblocks, at..at + len);
    let mut occupied = Vec::new();
    decode_group(data, kind, 0, Kernel::best(16), &mut occupied);
    // Every count is needed to find where the values start.
    let n = occupied.len();
    let counts = p.get(Documents, body..body + n).to_vec();
    p.items.directory += n as u64;
    Some(Chunk {
        occupied,
        counts,
        containers_at: body + n,
    })
}

impl Cursor for ContainerCursor {
    fn read(&mut self, p: &mut Probe, j: u32, out: &mut Vec<Posting>) {
        if p.len(Documents) == 0 {
            return;
        }
        let sb = self.g.sb as usize;
        let number = j / CHUNK as u32;
        if self.chunk.as_ref().is_none_or(|c| c.0 != number) {
            self.chunk = Some((number, load_chunk(p, self.g, number as usize)));
        }
        let Some((_, Some(c))) = &self.chunk else {
            return;
        };
        let local = j % CHUNK as u32;
        let Ok(rank) = c.occupied.binary_search_by_key(&local, |x| x.0) else {
            return;
        };
        let docs = |c: &u8| usize::from(*c) + 1;
        let size = |c: &u8| docs(c).min(sb / 8);
        let k = docs(&c.counts[rank]);
        let at = c.containers_at + c.counts[..rank].iter().map(size).sum::<usize>();
        let values_at = c.containers_at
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
        self.chunk = None;
    }
}

impl Layout for Reader {
    fn format(&self) -> &'static dyn Bs1Format {
        &formats::t56sb_containers::T56sbContainers
    }
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
        // The superblock level is the one of `t56_fdir`, and that reader touches nothing else.
        t56_fdir::Reader.read_maxima(g, p)
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        Box::new(ContainerCursor { g, chunk: None })
    }
}

// ---------------- the timed reader: the same steps without logging ----------------

/// One bit per nonzero value (all values are at most 255).
#[inline(always)]
fn nonzero_bits(values: &[u16; CHUNK]) -> [u64; 4] {
    let mut set = [0; 4];
    for (word, values) in set.iter_mut().zip(values.as_chunks::<64>().0) {
        for (i, v) in values.as_chunks::<16>().0.iter().enumerate() {
            *word |= u64::from(nonzero_16(v)) << (16 * i);
        }
    }
    set
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn nonzero_16(v: &[u16; 16]) -> u16 {
    use std::arch::x86_64::*;
    // SAFETY: SSE2 is part of every x86_64 CPU; the two unaligned loads cover exactly `v`.
    unsafe {
        let at = v.as_ptr().cast::<__m128i>();
        // Narrow 16 values to bytes, compare with 0, and take one bit per byte.
        let bytes = _mm_packus_epi16(_mm_loadu_si128(at), _mm_loadu_si128(at.add(1)));
        !(_mm_movemask_epi8(_mm_cmpeq_epi8(bytes, _mm_setzero_si128())) as u16)
    }
}

#[cfg(not(target_arch = "x86_64"))]
#[inline(always)]
fn nonzero_16(v: &[u16; 16]) -> u16 {
    (0..16).fold(0, |set, i| set | u16::from(v[i] != 0) << i)
}

pub struct ChunkState {
    kernel: Kernel,
    /// State of the `t56_fdir` reader, which does the maxima.
    maxima: t56_fdir::T56State,
    /// Chunk number the fields below describe, and whether the term has it.
    number: u32,
    present: bool,
    occupied: [u64; 4],
    ranks: [u16; 4],
    /// Start of each container and of its values, by rank.
    containers: [u32; CHUNK + 1],
    values: [u32; CHUNK + 1],
    unpacked: [u16; CHUNK],
}

impl ChunkState {
    fn load<const C: bool>(&mut self, t: &Stored, g: Geometry, number: u32, tally: &mut Tally) {
        self.number = number;
        self.present = false;
        // An empty term has no locators.
        if t.docs.len() == PAD {
            return;
        }
        let number = number as usize;
        let body = word(&t.docs, 4 * number) as usize;
        if body == 0 {
            return;
        }
        self.present = true;

        // The occupied superblocks, from the T56 group of maxima.
        let b = &t.sbs[..];
        let (record, slot) = (T56_HEADER + RECORD * (number / 32), number % 32);
        let kind = usize::from(b[record + 4 + slot]);
        let offset = u16::from_le_bytes([b[record + 36 + 2 * slot], b[record + 37 + 2 * slot]]);
        let at = payload_start(g) + 2 * (word(b, record) as usize + usize::from(offset));
        if kind > 8 {
            self.occupied = [0; 4];
            for &[p, _] in b[at..at + 2 * (kind - 8)].as_chunks::<2>().0 {
                self.occupied[usize::from(p) / 64] |= 1 << (p % 64);
            }
            if C {
                tally.positions += kind as u64 - 8;
                tally.impacts += kind as u64 - 8;
            }
        } else {
            let data = as_words(&b[at..at + 32 * kind]);
            self.kernel.unpack(16, kind, data, &mut self.unpacked);
            self.occupied = nonzero_bits(&self.unpacked);
            if C {
                tally.impacts += CHUNK as u64;
            }
        }
        for i in 1..4 {
            self.ranks[i] = self.ranks[i - 1] + self.occupied[i - 1].count_ones() as u16;
        }
        let n = usize::from(self.ranks[3]) + self.occupied[3].count_ones() as usize;

        // The place of every container and of its values, from the counts.
        let mut container = (body + n) as u32;
        let mut value = 0;
        for (i, &c) in t.docs[body..body + n].iter().enumerate() {
            self.containers[i] = container;
            self.values[i] = value;
            let k = u32::from(c) + 1;
            container += k.min(g.sb / 8);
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
    const NAME: &'static str = "t56sb_containers";
    fn state(g: Geometry) -> ChunkState {
        ChunkState {
            kernel: Kernel::best(16),
            maxima: t56_fdir::Reader::state(g),
            number: u32::MAX,
            present: false,
            occupied: [0; 4],
            ranks: [0; 4],
            containers: [0; CHUNK + 1],
            values: [0; CHUNK + 1],
            unpacked: [0; CHUNK],
        }
    }
    fn reset(s: &mut ChunkState) {
        t56_fdir::Reader::reset(&mut s.maxima);
        s.number = u32::MAX;
    }
    fn maxima<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut ChunkState,
        w: u16,
        ub: &mut [u16],
        tally: &mut Tally,
    ) {
        t56_fdir::Reader::maxima::<C>(t, g, &mut s.maxima, w, ub, tally);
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
        if s.number != j / CHUNK as u32 {
            s.load::<C>(t, g, j / CHUNK as u32, tally);
        }
        let (i, bit) = (j as usize % CHUNK / 64, j % 64);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::timed::replay;
    use crate::access::{Occupied, Term};
    use crate::bs1::formats::t56sb_containers::tests::all_chunk_kinds;
    use crate::bs1::superblock_maxima;

    #[test]
    fn nonzero_bits_match_the_values() {
        let mut values = [0u16; CHUNK];
        for (i, v) in values.iter_mut().enumerate() {
            *v = [0, 1, 0, 128, 255, 0, 0][i * i % 7];
        }
        values[255] = 255;
        let set = nonzero_bits(&values);
        for (i, &v) in values.iter().enumerate() {
            assert_eq!(set[i / 64] >> (i % 64) & 1 == 1, v != 0, "value {i}");
        }
    }

    #[test]
    fn costs_by_hand() {
        let g = Geometry { docs: 1024, sb: 64 };
        let list = [(5, 3), (70, 9), (600, 200)];
        let index = Occupied::new(g, &list);
        let mut t = Term::new(g, &Reader, &list, &index);
        // A 100-byte record and three pairs.
        assert_eq!(t.maxima().bytes, 100 + 6);
        let c = t.query(&[0, 1, 9]).cursor;
        // Record start, kind, offset, pairs; then locator, counts, containers, values.
        assert_eq!((c.bytes, c.regions), (4 + 1 + 2 + 6 + 4 + 3 + 3 + 3, 2));
        assert_eq!((c.items.positions, c.items.impacts), (3 + 3, 3 + 3));
        assert_eq!(c.items.directory, 1 + 1 + 3);
    }

    #[test]
    fn both_readers_on_every_kind_of_chunk() {
        for sb in [32, 64, 128] {
            let (docs, list) = all_chunk_kinds(sb);
            let g = Geometry { docs, sb };
            let index = Occupied::new(g, &list);
            let all: Vec<u32> = (0..g.superblocks() as u32).collect();
            // `Term` panics if the counting reader gives a wrong answer.
            let mut t = Term::new(g, &Reader, &list, &index);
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
            assert_eq!(nonzero(&got), list);
            assert_eq!(nonzero(&ub), superblock_maxima(&list, sb));
            assert_eq!(tally.positions, a.positions + b.positions);
            assert_eq!(tally.impacts, a.impacts + b.impacts);
        }
    }
}
