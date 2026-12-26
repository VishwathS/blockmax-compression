//! FROZEN. Access simulator: the counting readers give the right answers, and the counts match
//! numbers worked out by hand from each format's byte layout.
use codecs::access::probe::{Cost, Items};
use codecs::access::readers::ALL;
use codecs::access::{Geometry, Layout, MaximaRead, Occupied, QueryCost, Term};
use codecs::bs1::{Posting, superblock_maxima};

fn layout(name: &str) -> &'static dyn Layout {
    *ALL.iter().find(|l| l.format().name() == name).unwrap()
}

fn run(name: &str, g: Geometry, list: &[Posting], selected: &[u32]) -> (Cost, QueryCost) {
    let index = Occupied::new(g, list);
    let mut t = Term::new(g, layout(name), list, &index);
    (t.maxima(), t.query(selected))
}

fn cost(bytes: u64, regions: u64, positions: u64, impacts: u64, directory: u64) -> Cost {
    Cost {
        bytes,
        regions,
        items: Items {
            positions,
            impacts,
            directory,
        },
    }
}

/// 1,024 documents in superblocks of 64; superblocks 0, 1 and 9 hold one posting each.
const G: Geometry = Geometry { docs: 1024, sb: 64 };
const LIST: [Posting; 3] = [(5, 3), (70, 9), (600, 200)];

#[test]
fn reader_check_simdbp_by_hand() {
    // 4 groups: one 128-byte header, group 0 at 4 bits (128 B), group 2 at 8 bits (256 B).
    let (m, q) = run("simdbp", G, &LIST, &[0, 1, 2, 9, 12]);
    // 16 maxima in one group at 8 bits.
    assert_eq!(m, cost(128 + 256, 1, 0, 16, 1));
    assert_eq!(q.cursor, cost(128 + 128 + 256, 1, 0, 512, 4));
    // Each cold read pays for the header; group 2 starts 128 bytes after it.
    assert_eq!(q.cold, cost(256 + 256 + 384, 4, 0, 768, 12));
    // Superblock 12 is in the empty group 3: 256 more zeros, no more bytes.
    assert_eq!(q.with_empty, cost(512, 1, 0, 768, 4));
    assert_eq!((q.occupied, q.empty, q.useful), (3, 2, 3));
}

#[test]
fn reader_check_sb_containers_by_hand() {
    // Superblock level: u16, one 11-byte entry, 3 numbers, 3 maxima, 3 counts.
    let (m, q) = run("sb_containers", G, &LIST, &[0, 1, 9]);
    assert_eq!(m, cost(2 + 11 + 3 + 3, 1, 3, 3, 1));
    // Numbers and counts once, then 3 one-byte containers and 3 values.
    assert_eq!(q.cursor, cost(2 + 11 + 3 + 3 + 6, 2, 3 + 3, 3, 1 + 3));
    assert_eq!(q.with_empty, q.cursor);
}

#[test]
fn reader_check_t56_by_hand() {
    // One 100-byte record; group 0 holds two pairs, group 2 one pair.
    let (m, q) = run("t56_fdir", G, &LIST, &[0, 1, 9]);
    assert_eq!(m, cost(100 + 6, 1, 3, 3, 1));
    // The record's start (4), then a kind (1), an offset (2) and the pairs per group.
    assert_eq!(q.cursor, cost(4 + 2 * 3 + 6, 1, 3, 3, 2));
}

#[test]
fn reader_check_pef_by_hand() {
    // One partition: 12 + 13 bytes, 29 bits of Elias-Fano (7 low bits each), 3 values.
    let (m, q) = run("pef", G, &LIST, &[0, 1, 9]);
    assert_eq!((m.regions, m.items), (1, cost(0, 0, 3, 3, 1).items));
    // Superblocks 0 and 1 share a bucket, so each decodes both of its documents.
    assert_eq!(q.cursor, cost(12 + 13 + 4 + 3, 1, 2 + 2 + 1, 3, 2));
}

#[test]
fn reader_check_bic_by_hand() {
    // Documents: u32, frame (2 + 1 length bytes, 17 bits), 1 chunk header, residuals all
    // zero (0 bits), a 16-byte entry. Superblocks: 1 width byte, 3 maxima, u32 count.
    let (m, q) = run("bic_pfor32_sbd_res_dir", G, &LIST, &[0, 1, 9]);
    assert_eq!(m, cost(4 + 6 + 1 + 3, 2, 3, 3, 1));
    let items = cost(0, 0, 3, 3 + 3, 1 + 1 + 1 + 1 + 3).items;
    assert_eq!((q.cursor.bytes, q.cursor.regions), (4 + 6 + 1 + 16 + 8, 2));
    assert_eq!(q.cursor.items, items);
    // Adds a u32 in front, and the numbers 0, 1, 9: u32, two length bytes, 3 bits.
    let (m, q) = run("bic_pfor32_sbp_res_dir", G, &LIST, &[0, 1, 9]);
    assert_eq!(m, cost(4 + 1 + 3 + 7, 1, 3, 3, 1));
    assert_eq!((q.cursor.bytes, q.cursor.regions), (35 + 4, 2));
    assert_eq!(q.cursor.items, items);
}

#[test]
fn reader_check_only_one_layout_needs_a_full_decode() {
    let full: Vec<_> = ALL
        .iter()
        .filter(|l| l.maxima_read() == MaximaRead::FullDecode)
        .map(|l| l.format().name())
        .collect();
    assert_eq!(full, ["bic_pfor32_sbd_res_dir"]);
}

/// Lists with clusters, long gaps and full runs.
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
            step = [1, 1, 3, 20, 300, 5000][next(6) as usize];
        }
        left -= 1;
        d += 1 + next(step);
    }
    out
}

/// `Term` itself panics on a wrong answer, so this checks every reader on every superblock.
#[test]
fn reader_check_answers_are_right_and_counts_consistent() {
    for docs in [1, 63, 1000, 70_001] {
        for sb in [32, 64, 128] {
            let g = Geometry { docs, sb };
            let mut lists: Vec<_> = (1..12).map(|s| random_list(docs, s * 7919)).collect();
            lists.push(vec![]);
            lists.push(vec![(docs - 1, 255)]);
            lists.push((0..docs).map(|d| (d, 1 + (d % 255) as u8)).collect());
            for list in &lists {
                let index = Occupied::new(g, list);
                let all: Vec<u32> = (0..docs.div_ceil(sb)).collect();
                let some: Vec<u32> = all.iter().copied().filter(|j| j * 7 % 5 < 2).collect();
                for l in ALL {
                    let mut t = Term::new(g, *l, list, &index);
                    let size = t.encoded().total_bytes() as u64;
                    assert!(t.maxima().bytes <= size);
                    for selected in [&all, &some] {
                        let q = t.query(selected);
                        assert_eq!(q.occupied + q.empty, selected.len() as u64);
                        assert!(q.cursor.bytes <= q.with_empty.bytes);
                        assert!(q.with_empty.bytes <= size);
                        assert!(q.cursor.bytes <= q.cold.bytes);
                        assert!(q.cursor.items.impacts <= q.cold.items.impacts);
                        assert!(q.cursor.items.impacts >= q.useful);
                    }
                    let q = t.query(&all);
                    assert_eq!(q.occupied as usize, superblock_maxima(list, sb).len());
                    assert_eq!(q.useful as usize, list.len());
                }
            }
        }
    }
}

#[test]
#[should_panic(expected = "wrong postings")]
fn reader_check_a_wrong_answer_stops_the_run() {
    let mut other = LIST;
    other[1].1 = 10;
    let index = Occupied::new(G, &other);
    let mut t = Term::new(G, layout("sb_containers"), &LIST, &index);
    t.corrupt_reference(&other);
    t.query(&[0, 1]);
}
