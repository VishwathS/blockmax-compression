//! Readers of `min_nibbles_pfor`: look at the term's tag, then call the reader of that side.

use super::pfor128_skip::{self, Reader as Pfor};
use super::sb_containers_nibbles_implied::{self, Reader as Nibbles};
use crate::access::probe::{Level, Probe};
use crate::access::timed::{PAD, Scores, Stored, Tally, Timed};
use crate::access::{Cursor, Geometry, Layout};
use crate::bs1::formats::min_nibbles_pfor::{MinNibblesPfor, Side};
use crate::bs1::{Bs1Format, Posting};

/// The tag is the last byte of the superblock level. The cursor reads it once and keeps it.
pub struct Reader;

/// The reader of the side that the term's tag names (an empty term has no tag).
fn side(p: &mut Probe) -> &'static dyn Layout {
    let len = p.len(Level::Superblocks);
    if len == 0 {
        return &Nibbles;
    }
    p.items.directory += 1;
    match Side::from_tag(p.get(Level::Superblocks, len - 1..len)[0]) {
        Side::Nibbles => &Nibbles,
        Side::Pfor => &Pfor,
    }
}

struct MinCursor {
    g: Geometry,
    /// The side's own cursor, once the tag has been read.
    inner: Option<Box<dyn Cursor>>,
}

impl Cursor for MinCursor {
    fn read(&mut self, p: &mut Probe, j: u32, out: &mut Vec<Posting>) {
        let g = self.g;
        let inner = self.inner.get_or_insert_with(|| side(p).cursor(g));
        inner.read(p, j, out);
    }
    fn forget(&mut self) {
        self.inner = None;
    }
}

impl Layout for Reader {
    fn format(&self) -> &'static dyn Bs1Format {
        &MinNibblesPfor
    }
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
        side(p).read_maxima(g, p)
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        Box::new(MinCursor { g, inner: None })
    }
}

// ---------------- the timed reader: the same steps without logging ----------------

pub struct State {
    /// Side of the current term, once its tag has been read.
    side: Option<Side>,
    nibbles: sb_containers_nibbles_implied::State,
    pfor: pfor128_skip::State,
}

impl State {
    #[inline(always)]
    fn side(&mut self, t: &Stored) -> Side {
        *self.side.get_or_insert_with(|| {
            // The tag is just before the padding.
            match t.sbs.len() - PAD {
                0 => Side::Nibbles,
                len => Side::from_tag(t.sbs[len - 1]),
            }
        })
    }
}

impl Timed for Reader {
    type State = State;
    const NAME: &'static str = "min_nibbles_pfor";
    fn state(g: Geometry) -> State {
        State {
            side: None,
            nibbles: Nibbles::state(g),
            pfor: Pfor::state(g),
        }
    }
    fn reset(s: &mut State) {
        s.side = None;
        Nibbles::reset(&mut s.nibbles);
        Pfor::reset(&mut s.pfor);
    }
    fn maxima<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut State,
        w: u16,
        ub: &mut [u16],
        n: &mut Tally,
    ) {
        match s.side(t) {
            Side::Nibbles => Nibbles::maxima::<C>(t, g, &mut s.nibbles, w, ub, n),
            Side::Pfor => Pfor::maxima::<C>(t, g, &mut s.pfor, w, ub, n),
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
        match s.side(t) {
            Side::Nibbles => Nibbles::read::<C>(t, g, &mut s.nibbles, j, w, acc, n),
            Side::Pfor => Pfor::read::<C>(t, g, &mut s.pfor, j, w, acc, n),
        }
    }
}

/// These force the side of each term, so that every list goes through both readers.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::timed::replay;
    use crate::access::{Occupied, QueryCost, Term, probe::Cost};
    use crate::bs1::formats::min_nibbles_pfor::encode_as;
    use crate::bs1::{Encoded, formats, superblock_maxima};

    /// The format with a fixed side, and this file's counting reader over it.
    struct Forced<const PFOR: bool>;

    impl<const PFOR: bool> Bs1Format for Forced<PFOR> {
        fn name(&self) -> &'static str {
            "forced"
        }
        fn describe(&self) -> &'static str {
            "test aid"
        }
        fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
            let side = if PFOR { Side::Pfor } else { Side::Nibbles };
            encode_as(side, docs, sb, postings)
        }
        fn decode_blocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
            MinNibblesPfor.decode_blocks(docs, sb, enc)
        }
        fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
            MinNibblesPfor.decode_superblocks(docs, sb, enc)
        }
    }

    impl<const PFOR: bool> Layout for Forced<PFOR> {
        fn format(&self) -> &'static dyn Bs1Format {
            &Forced::<PFOR>
        }
        fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
            Reader.read_maxima(g, p)
        }
        fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
            Reader.cursor(g)
        }
    }

    /// Runs the counting reader (`Term` panics on a wrong answer). Returns the stored term.
    fn count(l: &dyn Layout, g: Geometry, p: &[Posting], sel: &[u32]) -> (Stored, Cost, QueryCost) {
        let index = Occupied::new(g, p);
        let mut t = Term::new(g, l, p, &index);
        let (maxima, query) = (t.maxima(), t.query(sel));
        (Stored::new(t.encoded()), maxima, query)
    }

    /// One query over `terms` (side and postings), replayed three times from the same states.
    fn check(g: Geometry, terms: &[(Side, &[Posting])], selected: &[u32]) {
        let mut want = Tally::default();
        let mut ub = vec![0u16; g.superblocks()];
        let mut scores = vec![0u16; g.superblocks() * g.sb as usize];
        let mut stored = Vec::new();
        for (&(side, list), w) in terms.iter().zip(1u16..) {
            let (forced, parent): (&dyn Layout, &dyn Layout) = match side {
                Side::Nibbles => (&Forced::<false>, &Nibbles),
                Side::Pfor => (&Forced::<true>, &Pfor),
            };
            let (bytes, maxima, query) = count(forced, g, list, selected);
            if !list.is_empty() {
                // Exactly the parent's work plus one tag byte per kind of read.
                let (_, m, q) = count(parent, g, list, selected);
                for (mine, parent) in [(maxima, m), (query.with_empty, q.with_empty)] {
                    assert_eq!(mine.bytes, parent.bytes + 1);
                    let mut items = parent.items;
                    items.directory += 1;
                    assert_eq!(mine.items, items);
                }
            }
            for c in [maxima, query.with_empty] {
                want.positions += c.items.positions;
                want.impacts += c.items.impacts;
            }
            stored.push((bytes, w));
            for (j, m) in superblock_maxima(list, g.sb) {
                ub[j as usize] += u16::from(m) * w;
            }
            for &(d, v) in list {
                scores[d as usize] += u16::from(v) * w;
            }
        }
        let refs: Vec<_> = stored.iter().map(|(t, w)| (t, *w)).collect();
        let mut states: Vec<_> = refs.iter().map(|_| Reader::state(g)).collect();
        // The second query gives each state a term of the other side.
        let mut turned = refs.clone();
        turned.rotate_left(1);
        for query in [&refs, &turned, &refs] {
            let (mut got, mut bounds) = (Tally::default(), vec![0; ub.len()]);
            let mut at = selected.iter();
            replay::<Reader, true>(
                g,
                query,
                selected,
                &mut states,
                &mut bounds,
                &mut got,
                |acc| {
                    let sb = g.sb as usize;
                    let first = *at.next().unwrap() as usize * sb;
                    assert_eq!(acc[..sb], scores[first..first + sb]);
                    assert!(acc[sb..].iter().all(|&x| x == 0));
                },
            );
            assert!(at.next().is_none());
            assert_eq!(bounds, ub);
            assert_eq!(got, want);
        }
    }

    /// Each list alone on both sides, then each list on one side with the next on the other,
    /// with all and with some superblocks selected.
    fn check_lists(g: Geometry, lists: &[Vec<Posting>]) {
        let all: Vec<u32> = (0..g.superblocks() as u32).collect();
        let some: Vec<u32> = all.iter().copied().filter(|j| j * 7 % 11 < 2).collect();
        for selected in [&all, &some] {
            for (i, a) in lists.iter().enumerate() {
                let b = &lists[(i + 1) % lists.len()];
                check(g, &[(Side::Nibbles, a)], selected);
                check(g, &[(Side::Pfor, a)], selected);
                check(g, &[(Side::Pfor, a), (Side::Nibbles, b)], selected);
            }
        }
    }

    #[test]
    fn both_sides_on_simple_lists() {
        for docs in [1, 1000, 70_001] {
            let every = |step: usize| -> Vec<Posting> {
                let docs = (0..docs).step_by(step);
                docs.map(|d| (d, (d % 255) as u8 + 1)).collect()
            };
            let last = vec![(docs - 1, 255)];
            let lists = [vec![], last, every(1), every(7), every(901)];
            for sb in [32, 64, 128] {
                check_lists(Geometry { docs, sb }, &lists);
            }
        }
    }

    #[test]
    fn both_sides_on_the_edge_cases_of_both_formats() {
        for sb in [32, 64, 128] {
            let (docs, lists) = formats::sb_containers_nibbles_implied::tests::edge_lists(sb);
            check_lists(Geometry { docs, sb }, &lists);
            let (docs, lists) = formats::pfor128_skip::tests::edge_lists();
            check_lists(Geometry { docs, sb }, &lists);
        }
    }
}
