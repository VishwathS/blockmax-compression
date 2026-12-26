//! Readers of `t56_bitmap`: the groups of `t56_fdir`, with directory entries only for the
//! non-empty groups. A bitmap says which groups those are; the rank of a group's bit (the
//! number of set bits before it) is the number of its entry.

use crate::access::probe::{Level, Probe};
use crate::access::timed::{Scores, Stored, Tally, Timed, add_dense, bump, load};
use crate::access::{Cursor, Geometry, Layout};
use crate::bs1::formats::bic_pfor32_sbd_dir::word;
use crate::bs1::formats::t56_bitmap::decode_group;
use crate::bs1::{Bs1Format, Posting, formats};
use crate::simdbp::Kernel;
use Level::{Documents, Superblocks};

const GROUP: usize = 256;

/// The cursor keeps the last decoded group and the section starts.
pub struct Reader;

/// The bitmap follows the 16-byte header. The number of occupied groups is its second field.
const BITMAP: usize = 16;
const COUNT_AT: usize = 4;
/// Bitmap words per stored rank.
const SPAN: usize = 8;
/// Occupied groups per stored base.
const CHUNK: usize = 32;

/// Where the sections of a level with `count > 0` occupied groups start.
#[derive(Clone, Copy, Default)]
struct Sections {
    ranks: usize,
    bases: usize,
    offsets: usize,
    kinds: usize,
    /// Odd when `count` is odd, so the payload cannot be read as `u16` words in place.
    payload: usize,
}

impl Sections {
    #[inline(always)]
    fn new(slots: usize, count: usize) -> Self {
        let words = slots.div_ceil(GROUP * 64);
        let ranks = BITMAP + 8 * words;
        let bases = ranks + 4 * words.div_ceil(SPAN);
        let offsets = bases + 4 * count.div_ceil(CHUNK);
        let kinds = offsets + 2 * count;
        Self {
            ranks,
            bases,
            offsets,
            kinds,
            payload: kinds + count,
        }
    }
}

/// Payload bytes of a group with this kind byte.
fn payload_len(kind: u8) -> usize {
    match kind {
        0..=8 => 32 * usize::from(kind),
        _ => 2 * usize::from(kind - 8),
    }
}

/// Finds occupied group number `rank`, decodes it and counts its numbers.
fn read_group(
    p: &mut Probe,
    level: Level,
    s: &Sections,
    rank: usize,
    origin: u32,
    out: &mut Vec<Posting>,
) {
    let base = p.u32(level, s.bases + 4 * (rank / CHUNK)) as usize;
    let at = s.offsets + 2 * rank;
    let offset = p.get(level, at..at + 2);
    let offset = usize::from(u16::from_le_bytes([offset[0], offset[1]]));
    let kind = p.get(level, s.kinds + rank..s.kinds + rank + 1)[0];
    let at = s.payload + 2 * (base + offset);
    let data = p.get(level, at..at + payload_len(kind));
    if kind > 8 {
        p.items.positions += u64::from(kind - 8);
        p.items.impacts += u64::from(kind - 8);
    } else {
        p.items.impacts += GROUP as u64;
    }
    decode_group(data, kind, origin, Kernel::best(16), out);
}

struct BitmapCursor {
    g: Geometry,
    /// Unknown before the first read; then `None` inside if the term has no postings.
    sections: Option<Option<Sections>>,
    group: Option<usize>,
    postings: Vec<Posting>,
}

impl BitmapCursor {
    fn load(&mut self, p: &mut Probe, group: usize) {
        self.postings.clear();
        let slots = self.g.docs as usize;
        let sections = *self.sections.get_or_insert_with(|| {
            let count = p.u32(Documents, COUNT_AT) as usize;
            (count > 0).then(|| Sections::new(slots, count))
        });
        // As in `t56_fdir`, finding a group counts as one directory item.
        p.items.directory += 1;
        let Some(s) = sections else {
            return;
        };
        let (i, bit) = (group / 64, group % 64);
        let bits = |b: &[u8]| u64::from_le_bytes(b.try_into().unwrap());
        let own = bits(p.get(Documents, BITMAP + 8 * i..BITMAP + 8 * i + 8));
        if own >> bit & 1 == 0 {
            return;
        }
        let first = i / SPAN * SPAN;
        let stored = p.u32(Documents, s.ranks + 4 * (i / SPAN));
        let before = p.get(Documents, BITMAP + 8 * first..BITMAP + 8 * i);
        let before: u32 = before.chunks(8).map(|b| bits(b).count_ones()).sum();
        let below = (own & ((1 << bit) - 1)).count_ones();
        let rank = (stored + before + below) as usize;
        let origin = (group * GROUP) as u32;
        read_group(p, Documents, &s, rank, origin, &mut self.postings);
    }
}

impl Cursor for BitmapCursor {
    fn read(&mut self, p: &mut Probe, j: u32, out: &mut Vec<Posting>) {
        let (start, end) = self.g.span(j);
        let group = start as usize / GROUP;
        if self.group != Some(group) {
            self.group = Some(group);
            self.load(p, group);
        }
        let inside = self.postings.iter().filter(|x| x.0 >= start && x.0 < end);
        out.extend(inside);
    }
    fn forget(&mut self) {
        self.group = None;
        self.sections = None;
    }
}

impl Layout for Reader {
    fn format(&self) -> &'static dyn Bs1Format {
        &formats::t56_bitmap::T56Bitmap
    }
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
        let mut out = Vec::new();
        p.items.directory += g.superblocks().div_ceil(GROUP) as u64;
        let count = p.u32(Superblocks, COUNT_AT) as usize;
        if count == 0 {
            return out;
        }
        let s = Sections::new(g.superblocks(), count);
        let bitmap = p.get(Superblocks, BITMAP..s.ranks);
        // Set bits come in rank order, so the stored ranks are not needed.
        let set = (0..8 * bitmap.len()).filter(|&i| bitmap[i / 8] >> (i % 8) & 1 == 1);
        for (rank, i) in set.enumerate() {
            read_group(p, Superblocks, &s, rank, (i * GROUP) as u32, &mut out);
        }
        out
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        Box::new(BitmapCursor {
            g,
            sections: None,
            group: None,
            postings: Vec::new(),
        })
    }
}

// ---------------- the timed reader: the same steps without logging ----------------

pub struct BitmapState {
    kernel: Kernel,
    /// Occupied groups of the document level; `usize::MAX` until the header is read.
    count: usize,
    /// Document level; valid when `count` is neither 0 nor `usize::MAX`.
    sections: Sections,
    group: usize,
    empty: bool,
    values: [u16; GROUP],
}

/// Kind byte and payload start of occupied group number `rank`.
#[inline(always)]
fn find(b: &[u8], s: &Sections, rank: usize) -> (usize, usize) {
    let at = s.offsets + 2 * rank;
    let offset = usize::from(u16::from_le_bytes([b[at], b[at + 1]]));
    let base = word(b, s.bases + 4 * (rank / CHUNK)) as usize;
    (
        usize::from(b[s.kinds + rank]),
        s.payload + 2 * (base + offset),
    )
}

/// Rank of group `i`, or `None` if the group is empty.
#[inline(always)]
fn rank_of(b: &[u8], s: &Sections, i: usize) -> Option<usize> {
    let (w, bit) = (i / 64, i % 64);
    let own = load(b, BITMAP + 8 * w);
    if own >> bit & 1 == 0 {
        return None;
    }
    let mut rank = word(b, s.ranks + 4 * (w / SPAN)) + (own & ((1 << bit) - 1)).count_ones();
    for before in w / SPAN * SPAN..w {
        rank += load(b, BITMAP + 8 * before).count_ones();
    }
    Some(rank as usize)
}

/// Unpacks a group of `width` bits. `data` may start at an odd address, so the words are
/// first copied to an aligned array, as the format's own decoder does.
#[inline(always)]
fn unpack(kernel: Kernel, width: usize, data: &[u8], values: &mut [u16; GROUP]) {
    let mut packed = [0u16; 128];
    let words = &mut packed[..16 * width];
    for (dst, &bytes) in words.iter_mut().zip(data.as_chunks::<2>().0) {
        *dst = u16::from_le_bytes(bytes);
    }
    kernel.unpack(16, width, words, values);
}

impl Timed for Reader {
    type State = BitmapState;
    const NAME: &'static str = "t56_bitmap";
    fn state(_: Geometry) -> BitmapState {
        BitmapState {
            kernel: Kernel::best(16),
            count: usize::MAX,
            sections: Sections::default(),
            group: usize::MAX,
            empty: true,
            values: [0; GROUP],
        }
    }
    fn reset(s: &mut BitmapState) {
        s.count = usize::MAX;
        s.group = usize::MAX;
    }
    fn maxima<const C: bool>(
        t: &Stored,
        _: Geometry,
        s: &mut BitmapState,
        w: u16,
        ub: &mut [u16],
        n: &mut Tally,
    ) {
        let b = &t.sbs[..];
        let count = word(b, COUNT_AT) as usize;
        if count == 0 {
            return;
        }
        let sections = Sections::new(ub.len(), count);
        let mut rank = 0;
        for i in 0..ub.len().div_ceil(GROUP * 64) {
            let mut set = load(b, BITMAP + 8 * i);
            while set != 0 {
                let group = 64 * i + set.trailing_zeros() as usize;
                set &= set - 1;
                let (kind, at) = find(b, &sections, rank);
                rank += 1;
                let out = &mut ub[GROUP * group..];
                if kind > 8 {
                    for &[p, v] in b[at..at + 2 * (kind - 8)].as_chunks::<2>().0 {
                        bump(&mut out[usize::from(p)], w, u16::from(v));
                    }
                    if C {
                        n.positions += kind as u64 - 8;
                        n.impacts += kind as u64 - 8;
                    }
                } else {
                    unpack(s.kernel, kind, &b[at..at + 32 * kind], &mut s.values);
                    // Stops after 256 values, or earlier at the end of the last group.
                    add_dense(out, &s.values, w);
                    if C {
                        n.impacts += GROUP as u64;
                    }
                }
            }
        }
    }
    #[inline]
    fn read<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut BitmapState,
        j: u32,
        w: u16,
        acc: &mut Scores,
        n: &mut Tally,
    ) {
        let start = (j * g.sb) as usize;
        let i = start / GROUP;
        if s.group != i {
            s.group = i;
            s.empty = true;
            let b = &t.docs[..];
            if s.count == usize::MAX {
                s.count = word(b, COUNT_AT) as usize;
                s.sections = Sections::new(g.docs as usize, s.count);
            }
            // A term without postings has no bitmap to look at.
            if s.count == 0 {
                return;
            }
            let Some(rank) = rank_of(b, &s.sections, i) else {
                return;
            };
            s.empty = false;
            let (kind, at) = find(b, &s.sections, rank);
            if kind > 8 {
                s.values.fill(0);
                for &[p, v] in b[at..at + 2 * (kind - 8)].as_chunks::<2>().0 {
                    s.values[usize::from(p)] = u16::from(v);
                }
                if C {
                    n.positions += kind as u64 - 8;
                    n.impacts += kind as u64 - 8;
                }
            } else {
                unpack(s.kernel, kind, &b[at..at + 32 * kind], &mut s.values);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::probe::{Cost, Items};
    use crate::access::timed::replay;
    use crate::access::{Occupied, Term};
    use crate::bs1::superblock_maxima;

    /// Checks both readers on every superblock. `Term` panics on a wrong counted answer.
    fn check(docs: u32, list: &[Posting]) {
        let g = Geometry { docs, sb: 64 };
        let index = Occupied::new(g, list);
        let mut term = Term::new(g, &Reader, list, &index);
        let all: Vec<u32> = (0..g.superblocks() as u32).collect();
        let mut want = Tally::default();
        for c in [term.maxima(), term.query(&all).with_empty] {
            want.positions += c.items.positions;
            want.impacts += c.items.impacts;
        }
        let stored = Stored::new(term.encoded());
        let mut bounds = vec![0u16; g.superblocks()];
        for (j, m) in superblock_maxima(list, g.sb) {
            bounds[j as usize] = 3 * u16::from(m);
        }
        let mut scores = vec![0u16; 64 * g.superblocks()];
        for &(d, v) in list {
            scores[d as usize] = 3 * u16::from(v);
        }
        let mut states = [Reader::state(g)];
        for _ in 0..2 {
            let (mut ub, mut got) = (vec![0; g.superblocks()], Tally::default());
            let mut blocks = scores.chunks(64);
            replay::<Reader, true>(
                g,
                &[(&stored, 3)],
                &all,
                &mut states,
                &mut ub,
                &mut got,
                |acc| assert_eq!(&acc[..64], blocks.next().unwrap()),
            );
            assert!(blocks.next().is_none());
            assert_eq!(ub, bounds);
            assert_eq!(got, want);
        }
    }

    /// The groups in `groups` occupied, every other one packed (100 values) and the rest as
    /// two pairs; first at the document level, then spread out to get the same groups at the
    /// superblock level.
    fn both(groups: &[u32]) {
        let mut list = Vec::new();
        for (k, &g) in groups.iter().enumerate() {
            let n = if k % 2 == 0 { 100 } else { 2 };
            list.extend((0..n).map(|i| (256 * g + 2 * i, 1 + ((7 * g + i) % 255) as u8)));
        }
        let slots = 256 * (groups.last().unwrap() + 1) - 3;
        check(slots, &list);
        let spread: Vec<_> = list.iter().map(|&(d, v)| (64 * d + d % 64, v)).collect();
        check(64 * slots, &spread);
    }

    #[test]
    fn odd_and_even_numbers_of_groups() {
        // The payload starts at an odd byte exactly when the number of groups is odd.
        assert_eq!(Sections::new(2000, 3).payload % 2, 1);
        assert_eq!(Sections::new(2000, 4).payload % 2, 0);
        both(&[1, 4, 6]);
        both(&[1, 4, 6, 7]);
    }

    #[test]
    fn word_and_rank_span_edges() {
        both(&[63, 64, 511, 512, 513]);
        both(&[0, 62, 63, 64, 65, 510, 511, 512, 513, 1024]);
    }

    #[test]
    fn more_than_one_base() {
        for n in [32, 33, 65] {
            both(&(0..n).map(|i| 3 * i).collect::<Vec<_>>());
        }
    }

    #[test]
    fn no_postings() {
        check(70_000, &[]);
    }

    #[test]
    fn costs_by_hand() {
        let g = Geometry { docs: 1024, sb: 64 };
        let list = [(5, 3), (70, 9), (600, 200)];
        let index = Occupied::new(g, &list);
        let mut term = Term::new(g, &Reader, &list, &index);
        let cost = |bytes, directory| Cost {
            bytes,
            regions: 1,
            items: Items {
                positions: 3,
                impacts: 3,
                directory,
            },
        };
        // Count, bitmap word, base, offset, kind, three pairs.
        assert_eq!(term.maxima(), cost(4 + 8 + 4 + 2 + 1 + 6, 1));
        // Count, word, rank and base once; offset and kind of groups 0 and 2; three pairs.
        let q = term.query(&[0, 1, 9]);
        assert_eq!(q.cursor, cost(4 + 8 + 4 + 4 + 2 * 3 + 6, 2));
        // Superblock 12 lies in the empty group 3: one more bit, no more bytes.
        let q = term.query(&[0, 1, 9, 12]);
        assert_eq!(q.with_empty, cost(32, 3));
    }
}
