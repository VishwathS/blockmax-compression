//! Readers of `mix5_t56_sbc`: those of `mix1_t56_sbc`, which follow only the stored tag and
//! do not know how the encoder chose it.

use super::mix1_t56_sbc::{MixState, Reader as Mix};
use crate::access::probe::Probe;
use crate::access::timed::{Scores, Stored, Tally, Timed};
use crate::access::{Cursor, Geometry, Layout};
use crate::bs1::formats::mix5_t56_sbc::Mix5T56Sbc;
use crate::bs1::{Bs1Format, Posting};

pub struct Reader;

impl Layout for Reader {
    fn format(&self) -> &'static dyn Bs1Format {
        &Mix5T56Sbc
    }
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
        Mix.read_maxima(g, p)
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        Mix.cursor(g)
    }
}

impl Timed for Reader {
    type State = MixState;
    const NAME: &'static str = "mix5_t56_sbc";
    fn state(g: Geometry) -> MixState {
        Mix::state(g)
    }
    fn reset(s: &mut MixState) {
        Mix::reset(s);
    }
    #[inline]
    fn maxima<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut MixState,
        w: u16,
        ub: &mut [u16],
        n: &mut Tally,
    ) {
        Mix::maxima::<C>(t, g, s, w, ub, n);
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
        Mix::read::<C>(t, g, s, j, w, acc, n);
    }
}

/// The frozen tests only reach the container side (no synthetic list is a busy term), so
/// these force the side of each term.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::timed::replay;
    use crate::access::{Occupied, Term};
    use crate::bs1::formats::mix1_t56_sbc::{Side, encode_as};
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
            Mix5T56Sbc.decode_blocks(docs, sb, enc)
        }
        fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
            Mix5T56Sbc.decode_superblocks(docs, sb, enc)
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

    /// One query over all lists, each stored on both sides, with both readers.
    fn check(g: Geometry, selected: &[u32]) {
        let sb = g.sb as usize;
        let mut want = Tally::default();
        let mut ub = vec![0u16; g.superblocks()];
        let mut scores = vec![0u16; g.superblocks() * sb];
        let mut stored = Vec::new();
        let sides: [&dyn Layout; 2] = [&Forced::<true>, &Forced::<false>];
        for list in lists(g.docs) {
            let index = Occupied::new(g, &list);
            for layout in sides {
                // The counting reader: `Term` panics on a wrong answer.
                let mut term = Term::new(g, layout, &list, &index);
                for c in [term.maxima(), term.query(selected).with_empty] {
                    want.positions += c.items.positions;
                    want.impacts += c.items.impacts;
                }
                let w = stored.len() as u16 + 1;
                stored.push((Stored::new(term.encoded()), w));
                for (j, m) in superblock_maxima(&list, g.sb) {
                    ub[j as usize] += u16::from(m) * w;
                }
                for &(d, v) in &list {
                    scores[d as usize] += u16::from(v) * w;
                }
            }
        }
        // The timed reader. The second query gives each state a term of the other side.
        let refs: Vec<_> = stored.iter().map(|(t, w)| (t, *w)).collect();
        let mut turned = refs.clone();
        turned.rotate_left(1);
        let mut states: Vec<_> = refs.iter().map(|_| Reader::state(g)).collect();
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

    #[test]
    fn both_readers_on_both_sides() {
        for docs in [1, 1000, 70_001] {
            for sb in [32, 64, 128] {
                let g = Geometry { docs, sb };
                let all: Vec<u32> = (0..docs.div_ceil(sb)).collect();
                let some: Vec<u32> = all.iter().copied().filter(|j| j * 7 % 11 < 2).collect();
                check(g, &all);
                check(g, &some);
            }
        }
    }
}
