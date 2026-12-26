//! FROZEN. The timed readers give the right scores and decode exactly the numbers their counting
//! twins count.
use codecs::access::readers::{self, ALL};
use codecs::access::timed::{self, Stored, Tally, Timed, Visitor};
use codecs::access::{Geometry, Occupied, Term};
use codecs::bs1::{Posting, superblock_maxima};

const W: [u16; 3] = [1, 32, 7];

fn check<L: Timed>(g: Geometry, lists: &[Vec<Posting>], selected: &[u32]) {
    let layout = *ALL.iter().find(|l| l.format().name() == L::NAME).unwrap();
    let mut want = Tally::default();
    let mut ub = vec![0u16; g.docs.div_ceil(g.sb) as usize];
    let mut scores = vec![0u16; g.docs.next_multiple_of(g.sb) as usize];
    let mut stored = Vec::new();
    for (list, w) in lists.iter().zip(W) {
        let index = Occupied::new(g, list);
        let mut t = Term::new(g, layout, list, &index);
        for c in [t.maxima(), t.query(selected).with_empty] {
            want.positions += c.items.positions;
            want.impacts += c.items.impacts;
        }
        stored.push(Stored::new(t.encoded()));
        for (j, m) in superblock_maxima(list, g.sb) {
            ub[j as usize] = ub[j as usize].saturating_add(u16::from(m) * w);
        }
        for &(d, v) in list {
            scores[d as usize] = scores[d as usize].saturating_add(u16::from(v) * w);
        }
    }
    let terms: Vec<_> = stored.iter().zip(W).collect();
    let mut states: Vec<_> = terms.iter().map(|_| L::state(g)).collect();
    // The second round starts from used states: nothing may carry over between queries.
    for _ in 0..2 {
        let (mut got, mut mine) = (Tally::default(), vec![0; ub.len()]);
        let mut at = 0;
        timed::replay::<L, true>(
            g,
            &terms,
            selected,
            &mut states,
            &mut mine,
            &mut got,
            |acc| {
                let sb = g.sb as usize;
                let first = selected[at] as usize * sb;
                assert_eq!(
                    acc[..sb],
                    scores[first..first + sb],
                    "{} at {first}",
                    L::NAME
                );
                assert!(acc[sb..].iter().all(|&x| x == 0));
                at += 1;
            },
        );
        assert_eq!(at, selected.len());
        assert!(mine == ub, "{}: wrong bounds", L::NAME);
        assert_eq!(
            got,
            want,
            "{}: decodes other numbers than it counts",
            L::NAME
        );
    }
}

fn random_list(docs: u32, seed: u64) -> Vec<Posting> {
    let mut x = seed | 1;
    let mut next = |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x % n
    };
    let (mut d, mut out) = (next(200), Vec::new());
    let (mut left, mut step) = (0, 1);
    while d < u64::from(docs) {
        out.push((d as u32, 1 + (next(255) >> next(8)) as u8 % 255));
        if left == 0 {
            left = next(400);
            step = [1, 2, 3, 20, 300, 5000][next(6) as usize];
        }
        left -= 1;
        d += 1 + next(step);
    }
    out
}

/// Checks every registered reader on some lists.
struct CheckAll<'a>(Geometry, &'a [Vec<Posting>], &'a [u32]);
impl Visitor for CheckAll<'_> {
    fn visit<L: Timed>(&mut self, _: &'static str) {
        check::<L>(self.0, self.1, self.2);
    }
}

struct Names(Vec<&'static str>);
impl Visitor for Names {
    fn visit<L: Timed>(&mut self, name: &'static str) {
        assert_eq!(name, L::NAME, "file name and Timed::NAME differ");
        self.0.push(name);
    }
}

#[test]
fn reader_check_names_agree() {
    let mut timed = Names(Vec::new());
    readers::each_timed(&mut timed);
    let counting: Vec<_> = ALL.iter().map(|l| l.format().name()).collect();
    assert_eq!(timed.0, counting, "file name and format name differ");
}

#[test]
fn reader_check_timed_match_their_twins() {
    for docs in [1, 63, 1000, 70_001, 400_000] {
        for sb in [32, 64, 128] {
            let g = Geometry { docs, sb };
            let mut queries: Vec<_> = (1..8u64)
                .map(|s| (0..3).map(|i| random_list(docs, 97 * s + 31 * i)).collect())
                .collect();
            queries.push(vec![
                vec![],
                vec![(docs - 1, 255)],
                (0..docs)
                    .map(|d| (d, 1 + (d % 255) as u8))
                    .collect::<Vec<_>>(),
            ]);
            let all: Vec<u32> = (0..docs.div_ceil(sb)).collect();
            let some: Vec<u32> = all.iter().copied().filter(|j| j * 7 % 11 < 2).collect();
            for lists in &queries {
                for selected in [&all, &some] {
                    readers::each_timed(&mut CheckAll(g, lists, selected));
                }
            }
        }
    }
}
