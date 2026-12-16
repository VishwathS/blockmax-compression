//! FROZEN generic tests: every registered block-size-one format must round-trip these edge
//! cases at every superblock size. A new format is tested here automatically once it is in
//! `codecs::bs1::formats::ALL`.

use codecs::bs1::{Bs1Format, Check, Posting, check_roundtrip, formats};

const DOCS: u32 = 10_000; // not a multiple of 32, 64 or 128: the last superblock is partial

fn cases() -> Vec<(&'static str, Vec<Posting>)> {
    let mut v = vec![
        ("empty", vec![]),
        ("first doc", vec![(0, 1)]),
        ("last doc", vec![(DOCS - 1, 255)]),
        ("first and last", vec![(0, 255), (DOCS - 1, 1)]),
        (
            "one full superblock",
            (0..128).map(|d| (d, (d % 255 + 1) as u8)).collect(),
        ),
        (
            "every doc",
            (0..DOCS).map(|d| (d, (d * 7 % 255 + 1) as u8)).collect(),
        ),
        ("all 255", (0..DOCS).step_by(3).map(|d| (d, 255)).collect()),
        ("all 1", (0..DOCS).step_by(5).map(|d| (d, 1)).collect()),
        ("partial tail", (DOCS - 40..DOCS).map(|d| (d, 16)).collect()),
    ];
    // Deterministic pseudo-random sparse terms with mixed impacts.
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    for density in [2u64, 20, 200, 2000] {
        let mut list = Vec::new();
        for d in 0..DOCS {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            if x.is_multiple_of(density) {
                list.push((d, (x >> 32) as u8 | 1));
            }
        }
        v.push(("random", list));
    }
    v
}

#[test]
fn names_are_unique_and_well_formed() {
    let mut names: Vec<_> = formats::ALL.iter().map(|f| f.name()).collect();
    for n in &names {
        assert!(
            !n.is_empty()
                && n.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
            "bad name {n:?}"
        );
    }
    names.sort();
    let len = names.len();
    names.dedup();
    assert_eq!(names.len(), len, "duplicate format names");
}

#[test]
fn every_format_roundtrips_every_case() {
    for f in formats::ALL {
        for sb in [32, 64, 128] {
            for (label, postings) in cases() {
                let enc = f.encode(DOCS, sb, &postings);
                let copy = enc.clone();
                assert_eq!(
                    check_roundtrip(*f as &dyn Bs1Format, DOCS, sb, &postings, &copy),
                    Check::Ok,
                    "format {} sb {sb} case {label}",
                    f.name()
                );
                // Deterministic: the same input gives the same bytes.
                assert_eq!(
                    f.encode(DOCS, sb, &postings),
                    enc,
                    "format {} not deterministic",
                    f.name()
                );
            }
        }
    }
}
