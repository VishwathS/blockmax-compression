//! Readers of `mix1_t56_sbc`: look at the term's tag, then call the reader of that side.

use super::sb_containers::{ChunkState, Reader as Small};
use super::t56_fdir::{Reader as Fast, T56State};
use crate::access::probe::{Level, Probe};
use crate::access::timed::{PAD, Scores, Stored, Tally, Timed};
use crate::access::{Cursor, Geometry, Layout};
use crate::bs1::formats::mix1_t56_sbc::{Mix1T56Sbc, Side};
use crate::bs1::{Bs1Format, Posting};

/// The tag is the last byte of the superblock level. The cursor reads it once and keeps it.
pub struct Reader;

/// The reader of the side that the term's tag names (an empty term has no tag).
fn side(p: &mut Probe) -> &'static dyn Layout {
    let len = p.len(Level::Superblocks);
    if len == 0 {
        return &Small;
    }
    p.items.directory += 1;
    match Side::from_tag(p.get(Level::Superblocks, len - 1..len)[0]) {
        Side::Containers => &Small,
        Side::T56 => &Fast,
    }
}

struct MixCursor {
    g: Geometry,
    /// The side's own cursor, once the tag has been read.
    inner: Option<Box<dyn Cursor>>,
}

impl Cursor for MixCursor {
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
        &Mix1T56Sbc
    }
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
        side(p).read_maxima(g, p)
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        Box::new(MixCursor { g, inner: None })
    }
}

// ---------------- the timed reader: the same steps without logging ----------------

pub struct MixState {
    /// Side of the current term, once its tag has been read.
    side: Option<Side>,
    small: ChunkState,
    fast: T56State,
}

impl MixState {
    #[inline(always)]
    fn side(&mut self, t: &Stored) -> Side {
        *self.side.get_or_insert_with(|| {
            // The tag is just before the padding.
            match t.sbs.len() - PAD {
                0 => Side::Containers,
                len => Side::from_tag(t.sbs[len - 1]),
            }
        })
    }
}

impl Timed for Reader {
    type State = MixState;
    const NAME: &'static str = "mix1_t56_sbc";
    fn state(g: Geometry) -> MixState {
        MixState {
            side: None,
            small: Small::state(g),
            fast: Fast::state(g),
        }
    }
    fn reset(s: &mut MixState) {
        s.side = None;
        Small::reset(&mut s.small);
        Fast::reset(&mut s.fast);
    }
    fn maxima<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut MixState,
        w: u16,
        ub: &mut [u16],
        n: &mut Tally,
    ) {
        match s.side(t) {
            Side::Containers => Small::maxima::<C>(t, g, &mut s.small, w, ub, n),
            Side::T56 => Fast::maxima::<C>(t, g, &mut s.fast, w, ub, n),
        }
    }
    #[inline]
    fn read<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut MixState,
        j: u32,
        w: u16,
        acc: &mut Scores,
        n: &mut Tally,
    ) {
        match s.side(t) {
            Side::Containers => Small::read::<C>(t, g, &mut s.small, j, w, acc, n),
            Side::T56 => Fast::read::<C>(t, g, &mut s.fast, j, w, acc, n),
        }
    }
}

/// The frozen tests only reach the container side (no synthetic list is a busy term), so
/// these force the side of each term.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::timed::replay;
    use crate::access::{Occupied, QueryCost, Term, probe::Cost};
    use crate::bs1::formats::mix1_t56_sbc::encode_as;
    use crate::bs1::{Encoded, superblock_maxima};

    /// The format with a fixed side, and this file's counting reader over it.
    struct Forced<const T56: bool>;

    impl<const T56: bool> Bs1Format for Forced<T56> {
        fn name(&self) -> &'static str {
            "forced"
        }
        fn describe(&self) -> &'static str {
            "test aid"
        }
        fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
            let side = if T56 { Side::T56 } else { Side::Containers };
            encode_as(side, docs, sb, postings)
        }
        fn decode_blocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
            Mix1T56Sbc.decode_blocks(docs, sb, enc)
        }
        fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
            Mix1T56Sbc.decode_superblocks(docs, sb, enc)
        }
    }

    impl<const T56: bool> Layout for Forced<T56> {
        fn format(&self) -> &'static dyn Bs1Format {
            &Forced::<T56>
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

    /// One query over `terms` (side and postings), replayed twice from the same states.
    fn check(g: Geometry, terms: &[(Side, Vec<Posting>)], selected: &[u32]) {
        let mut want = Tally::default();
        let mut ub = vec![0u16; g.superblocks()];
        let mut scores = vec![0u16; g.superblocks() * g.sb as usize];
        let mut stored = Vec::new();
        for ((side, list), w) in terms.iter().zip(1u16..) {
            let (forced, parent): (&dyn Layout, &dyn Layout) = match side {
                Side::Containers => (&Forced::<false>, &Small),
                Side::T56 => (&Forced::<true>, &Fast),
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
        // The second query gives each state a term of another side.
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

    fn lists(docs: u32) -> Vec<Vec<Posting>> {
        let every = |step: usize| -> Vec<Posting> {
            let docs = (0..docs).step_by(step);
            docs.map(|d| (d, (d % 255) as u8 + 1)).collect()
        };
        vec![
            vec![],
            vec![(docs - 1, 255)],
            every(1),
            every(7),
            every(901),
        ]
    }

    /// Calls `f` with every geometry, and with all or some superblocks selected.
    fn each_case(f: impl Fn(Geometry, &[u32])) {
        for docs in [1, 1000, 70_001] {
            for sb in [32, 64, 128] {
                let g = Geometry { docs, sb };
                let all: Vec<u32> = (0..docs.div_ceil(sb)).collect();
                let some: Vec<u32> = all.iter().copied().filter(|j| j * 7 % 11 < 2).collect();
                f(g, &all);
                f(g, &some);
            }
        }
    }

    #[test]
    fn t56_side_alone() {
        each_case(|g, selected| {
            for list in lists(g.docs) {
                check(g, &[(Side::T56, list)], selected);
            }
        });
    }

    #[test]
    fn both_sides_in_one_query() {
        each_case(|g, selected| {
            for a in lists(g.docs) {
                for b in lists(g.docs) {
                    let terms = [(Side::T56, a.clone()), (Side::Containers, b)];
                    check(g, &terms, selected);
                }
            }
        });
    }
}
