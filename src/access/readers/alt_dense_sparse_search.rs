//! Readers of `alt_dense_sparse_search`: dense stretches and sparse postings, nothing packed,
//! found by binary search because the stretch headers hold running totals.

use std::hint::select_unpredictable;

use crate::access::probe::{Level, Probe};
use crate::access::timed::{PAD, Scores, Stored, Tally, Timed, bump};
use crate::access::{Cursor, Geometry, Layout};
use crate::bs1::formats::alt_dense_sparse::{ENTRY, u16_at};
use crate::bs1::formats::alt_dense_sparse_search::{HEADER, Region, Stretch, body_offset, regions};
use crate::bs1::{Bs1Format, Posting, formats};
use Level::{Documents, Superblocks};

/// One superblock lies in one region, whose table entry the cursor keeps. Two binary searches
/// (stretch headers, then the sparse slots between two headers' totals) lead to its bytes.
///
/// Counting: every sparse slot looked at is a position, also those a search only compares.
/// Every dense byte is an impact, zeros included. Table entries and headers are directory.
pub struct Reader;

/// The first index in `lo..hi` where `before` is false, or `hi`. `before` must be true up to
/// some index and false from there on. Halving without a branch on the outcome.
#[inline(always)]
fn search(lo: usize, hi: usize, mut before: impl FnMut(usize) -> bool) -> usize {
    let (mut base, mut size) = (lo, hi - lo);
    if size == 0 {
        return lo;
    }
    while size > 1 {
        let half = size / 2;
        base = select_unpredictable(before(base + half), base + half, base);
        size -= half;
    }
    base + usize::from(before(base))
}

struct SearchCursor {
    g: Geometry,
    /// Nonempty regions of the term.
    count: Option<usize>,
    /// The last region looked for, and what the table says about it.
    region: Option<(u32, Option<Region>)>,
}

impl SearchCursor {
    fn find_region(&mut self, p: &mut Probe, number: u32) -> Option<Region> {
        let count = *self
            .count
            .get_or_insert_with(|| usize::from(u16_at(p.get(Documents, 0..2), 0)));
        let i = search(0, count, |i| {
            p.items.directory += 1;
            let at = 2 + ENTRY * i;
            u32::from(u16_at(p.get(Documents, at..at + 2), 0)) < number
        });
        if i == count {
            return None;
        }
        let at = 2 + ENTRY * i;
        p.items.directory += 1;
        let entry = p.get(Documents, at..at + ENTRY);
        if u32::from(u16_at(entry, 0)) != number {
            return None;
        }
        let end = if i + 1 < count {
            p.u32(Documents, at + ENTRY + 2) as usize
        } else {
            p.len(Documents)
        };
        Some(Region::parse(entry, end))
    }
}

/// Header `i` of a region.
fn stretch(p: &mut Probe, r: &Region, i: usize) -> Stretch {
    p.items.directory += 1;
    let at = r.headers_at + HEADER * i;
    Stretch::parse(p.get(Documents, at..at + HEADER))
}

/// Sparse slot `i` of a region.
fn sparse_slot(p: &mut Probe, r: &Region, i: usize) -> usize {
    p.items.positions += 1;
    let at = r.slots_at + 2 * i;
    usize::from(u16_at(p.get(Documents, at..at + 2), 0))
}

impl Cursor for SearchCursor {
    fn read(&mut self, p: &mut Probe, j: u32, out: &mut Vec<Posting>) {
        if p.len(Documents) == 0 {
            return;
        }
        let doc = j * self.g.sb;
        let number = doc >> 16;
        if self.region.is_none_or(|x| x.0 != number) {
            self.region = Some((number, self.find_region(p, number)));
        }
        let Some((_, Some(r))) = self.region else {
            return;
        };
        let origin = number << 16;
        // The superblock's slots are start..end; `end` can be 65,536.
        let start = (doc - origin) as usize;
        let end = start + self.g.sb as usize;
        let already = out.len();

        // From the last stretch that starts at or before the superblock.
        let after = search(0, r.stretches, |i| stretch(p, &r, i).first <= start);
        let mut i = after.saturating_sub(1);
        let mut current = (i < r.stretches).then(|| stretch(p, &r, i));
        let lo = match current {
            Some(s) if after > 0 => s.sparse_before,
            _ => 0,
        };
        let hi = loop {
            let Some(s) = current else { break r.sparse };
            if s.first >= end {
                break s.sparse_before;
            }
            i += 1;
            current = (i < r.stretches).then(|| stretch(p, &r, i));
            let length = current.map_or(r.dense(), |n| n.dense_before) - s.dense_before;
            let (from, to) = (s.first.max(start), (s.first + length).min(end));
            if from < to {
                let at = r.dense_at + s.dense_before + from - s.first;
                let bytes = p.get(Documents, at..at + to - from);
                p.items.impacts += bytes.len() as u64;
                let slots = origin + from as u32..;
                out.extend(slots.zip(bytes.iter().copied()).filter(|x| x.1 != 0));
            }
        };

        let first = search(lo, hi, |i| sparse_slot(p, &r, i) < start);
        for i in first..hi {
            let slot = sparse_slot(p, &r, i);
            if slot >= end {
                break;
            }
            p.items.impacts += 1;
            let value = p.get(Documents, r.values_at + i..r.values_at + i + 1)[0];
            out.push((origin + slot as u32, value));
        }
        out[already..].sort_unstable();
    }
    fn forget(&mut self) {
        self.count = None;
        self.region = None;
    }
}

impl Layout for Reader {
    fn format(&self) -> &'static dyn Bs1Format {
        &formats::alt_dense_sparse_search::AltDenseSparseSearch
    }
    /// Needs every byte of the superblock level.
    fn read_maxima(&self, _: Geometry, p: &mut Probe) -> Vec<Posting> {
        let mut out = Vec::new();
        let row = p.get(Superblocks, 0..p.len(Superblocks));
        if row.is_empty() {
            return out;
        }
        for r in regions(row) {
            p.items.directory += 1 + r.stretches as u64;
            p.items.positions += r.sparse as u64;
            p.items.impacts += (r.sparse + r.dense()) as u64;
            let origin = r.number << 16;
            for i in 0..r.sparse {
                let slot = u32::from(u16_at(row, r.slots_at + 2 * i));
                out.push((origin + slot, row[r.values_at + i]));
            }
            let header = |i| Stretch::parse(&row[r.headers_at + HEADER * i..][..HEADER]);
            for i in 0..r.stretches {
                let s = header(i);
                let end = if i + 1 < r.stretches {
                    header(i + 1).dense_before
                } else {
                    r.dense()
                };
                let bytes = &row[r.dense_at..][s.dense_before..end];
                let slots = origin + s.first as u32..;
                out.extend(slots.zip(bytes.iter().copied()).filter(|x| x.1 != 0));
            }
        }
        // Search adds to an array and needs no order; the simulator compares sorted lists.
        out.sort_unstable();
        out
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        Box::new(SearchCursor {
            g,
            count: None,
            region: None,
        })
    }
}

// ---------------- the timed reader: the same steps without logging ----------------

pub struct State {
    /// Region number the next two fields describe; `u32::MAX` if none.
    number: u32,
    present: bool,
    region: Region,
}

impl State {
    fn enter(&mut self, t: &Stored, number: u32) {
        self.number = number;
        self.present = false;
        let row = &t.docs[..t.docs.len() - PAD];
        if row.is_empty() {
            return;
        }
        let count = usize::from(u16_at(row, 0));
        let entries = row[2..2 + ENTRY * count].as_chunks::<ENTRY>().0;
        let i = search(0, count, |i| u32::from(u16_at(&entries[i], 0)) < number);
        if i < count && u32::from(u16_at(&entries[i], 0)) == number {
            let end = entries.get(i + 1).map_or(row.len(), |e| body_offset(e));
            self.region = Region::parse(&entries[i], end);
            self.present = true;
        }
    }
}

/// `add_dense` for values stored as bytes.
#[inline(always)]
fn add_bytes(out: &mut [u16], values: &[u8], w: u16) {
    for (o, &v) in out.iter_mut().zip(values) {
        bump(o, w, u16::from(v));
    }
}

impl Timed for Reader {
    type State = State;
    const NAME: &'static str = "alt_dense_sparse_search";
    fn state(_: Geometry) -> State {
        State {
            number: u32::MAX,
            present: false,
            region: Region::default(),
        }
    }
    fn reset(s: &mut State) {
        s.number = u32::MAX;
    }
    fn maxima<const C: bool>(
        t: &Stored,
        _: Geometry,
        _: &mut State,
        w: u16,
        ub: &mut [u16],
        n: &mut Tally,
    ) {
        let row = &t.sbs[..t.sbs.len() - PAD];
        if row.is_empty() {
            return;
        }
        for r in regions(row) {
            let out = &mut ub[(r.number << 16) as usize..];
            let slots = row[r.slots_at..r.values_at].as_chunks::<2>().0;
            for (&slot, &v) in slots.iter().zip(&row[r.values_at..r.dense_at]) {
                bump(
                    &mut out[usize::from(u16::from_le_bytes(slot))],
                    w,
                    u16::from(v),
                );
            }
            let headers = row[r.headers_at..r.slots_at].as_chunks::<HEADER>().0;
            let dense = &row[r.dense_at..r.end];
            for (i, h) in headers.iter().enumerate() {
                let s = Stretch::parse(h);
                let next = headers.get(i + 1);
                let end = next.map_or(dense.len(), |h| Stretch::parse(h).dense_before);
                add_bytes(&mut out[s.first..], &dense[s.dense_before..end], w);
            }
            if C {
                n.positions += r.sparse as u64;
                n.impacts += (r.sparse + dense.len()) as u64;
            }
        }
    }
    #[inline]
    fn read<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut State,
        j: u32,
        w: u16,
        acc: &mut Scores,
        n: &mut Tally,
    ) {
        let doc = j * g.sb;
        if s.number != doc >> 16 {
            s.enter(t, doc >> 16);
        }
        if !s.present {
            return;
        }
        let r = &s.region;
        let start = (doc & 0xffff) as usize;
        let end = start + g.sb as usize;

        let headers = t.docs[r.headers_at..r.slots_at].as_chunks::<HEADER>().0;
        let after = search(0, headers.len(), |i| {
            usize::from(u16_at(&headers[i], 2)) <= start
        });
        let mut i = after.saturating_sub(1);
        let mut current = headers.get(i).map(|h| Stretch::parse(h));
        let lo = match current {
            Some(s) if after > 0 => s.sparse_before,
            _ => 0,
        };
        let hi = loop {
            let Some(s) = current else { break r.sparse };
            if s.first >= end {
                break s.sparse_before;
            }
            i += 1;
            current = headers.get(i).map(|h| Stretch::parse(h));
            let length = current.map_or(r.dense(), |n| n.dense_before) - s.dense_before;
            let (from, to) = (s.first.max(start), (s.first + length).min(end));
            if from < to {
                let at = r.dense_at + s.dense_before + from - s.first;
                let bytes = &t.docs[at..at + to - from];
                add_bytes(&mut acc[from - start..], bytes, w);
                if C {
                    n.impacts += bytes.len() as u64;
                }
            }
        };

        let slots = t.docs[r.slots_at..r.values_at].as_chunks::<2>().0;
        let values = &t.docs[r.values_at..r.dense_at];
        let first = search(lo, hi, |i| {
            if C {
                n.positions += 1;
            }
            usize::from(u16::from_le_bytes(slots[i])) < start
        });
        for (&slot, &v) in slots[first..hi].iter().zip(&values[first..hi]) {
            let slot = usize::from(u16::from_le_bytes(slot));
            if C {
                n.positions += 1;
            }
            if slot >= end {
                break;
            }
            if C {
                n.impacts += 1;
            }
            bump(&mut acc[(slot - start) % 128], w, u16::from(v));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::timed::replay;
    use crate::access::{Occupied, Term};
    use crate::bs1::formats::alt_dense_sparse_search::tests::{DOCS, edge_lists, mixed_superblock};
    use crate::bs1::superblock_maxima;

    #[test]
    fn search_finds_the_first_false() {
        for len in 0..40 {
            for answer in 0..=len {
                assert_eq!(search(5, 5 + len, |i| i < 5 + answer), 5 + answer);
            }
        }
    }

    #[test]
    fn costs_by_hand() {
        let g = Geometry { docs: 1024, sb: 64 };
        let list = [(5, 3), (70, 9), (600, 200)];
        let index = Occupied::new(g, &list);
        let mut t = Term::new(g, &Reader, &list, &index);
        // Region count, one entry, three sparse postings of 3 bytes, at both levels.
        assert_eq!(t.maxima().bytes, 2 + 10 + 9);
        let q = t.query(&[0, 1, 2, 9]);
        assert_eq!((q.cursor.bytes, q.cursor.regions), (2 + 10 + 9, 1));
        assert_eq!((q.cursor.items.impacts, q.with_empty.items.impacts), (3, 3));
    }

    #[test]
    fn a_superblock_inside_a_stretch_reads_only_its_own_bytes() {
        let g = Geometry {
            docs: 4000,
            sb: 128,
        };
        let list: Vec<Posting> = (1000..3000).map(|d| (d, 7)).collect();
        let index = Occupied::new(g, &list);
        let c = Term::new(g, &Reader, &list, &index).query(&[8]).cursor;
        // Region count, entry, one header and 128 dense bytes; no sparse slots to search.
        assert_eq!(c.bytes, 2 + 10 + 6 + 128);
        assert_eq!((c.items.positions, c.items.impacts), (0, 128));
    }

    #[test]
    fn a_superblock_with_two_stretches_and_sparse_postings() {
        let g = Geometry { docs: DOCS, sb: 32 };
        let list = mixed_superblock();
        let index = Occupied::new(g, &list);
        let c = Term::new(g, &Reader, &list, &index).query(&[200]).cursor;
        // 6400..=6405 and 6424..=6431 dense, 6412 and 6417 sparse.
        assert_eq!(c.items.impacts, 6 + 8 + 2);
    }

    #[test]
    fn both_readers_on_every_superblock_of_the_edge_cases() {
        for sb in [32, 64, 128] {
            let g = Geometry { docs: DOCS, sb };
            let all: Vec<u32> = (0..g.superblocks() as u32).collect();
            for list in &edge_lists() {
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
                let decoded = Reader.format().decode_blocks(DOCS, sb, t.encoded());
                assert_eq!(nonzero(&got), decoded);
                assert_eq!(decoded, *list);
                assert_eq!(nonzero(&ub), superblock_maxima(list, sb));
                assert_eq!(tally.positions, a.positions + b.positions);
                assert_eq!(tally.impacts, a.impacts + b.impacts);
            }
        }
    }
}
