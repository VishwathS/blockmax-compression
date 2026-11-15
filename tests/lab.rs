//! Round-trip and size tests for the codec lab (`codecs::lab`).
//!
//! Every codec in `LabEntry::all()` is checked on synthetic rows of many shapes and
//! lengths: whole-row decode and EVERY window must give back the input, and the size
//! breakdown must add up. Then format-specific checks (hand-computed sizes, sparse vs
//! dense choice, threshold, mask), and an end-to-end pass over every row of the smoke
//! grids (`$HOME/data/smoke_128_8`, override with `GRID_SMOKE_PREFIX`; SKIPPED if
//! missing unless `GRID_SMOKE_REQUIRE=1`).

use std::path::PathBuf;

use codecs::grid::Grid;
use codecs::lab::hybrid::{HybridMask, HybridMaskBranchless, ParkerHybridRepro, lower_bound_pos};
use codecs::lab::pfor::PFor256;
use codecs::lab::{
    CodecVisitor, LabCodec, LabEntry, SplitMix64, WINDOW, basic::LabRaw, num_windows,
};

/// Checks one codec on one row: full decode, every window, parts add up.
fn check_row<C: LabCodec>(codec: &C, values: &[u8], what: &str) {
    let row = codec.encode(values);
    let name = codec.name();
    assert_eq!(codec.len(&row), values.len(), "{name} {what}: len");
    let parts = codec.parts(&row);
    assert_eq!(
        parts.total(),
        codec.stored_bytes(&row),
        "{name} {what}: parts"
    );
    let mut all = vec![0xFFFFu16; values.len()];
    codec.decode_all(&row, &mut all);
    for (i, (&a, &v)) in all.iter().zip(values).enumerate() {
        assert_eq!(a, u16::from(v), "{name} {what}: decode_all value {i}");
    }
    let mut out = [0xFFFFu16; WINDOW];
    for w in 0..num_windows(values.len()) {
        out.fill(0xFFFF); // garbage in: every slot must be written
        codec.decode_window(&row, w, &mut out);
        for (j, &o) in out.iter().enumerate() {
            let i = w * WINDOW + j;
            let want = values.get(i).map_or(0, |&v| u16::from(v));
            assert_eq!(o, want, "{name} {what}: window {w} slot {j}");
        }
    }
}

/// Synthetic rows: (description, values).
fn synthetic_rows() -> Vec<(String, Vec<u8>)> {
    let mut rows = Vec::new();
    let lens = [
        0usize, 1, 15, 16, 17, 255, 256, 257, 511, 512, 1000, 4097, 70_001,
    ];
    let mut rng = SplitMix64::new(2026);
    for &n in &lens {
        rows.push((format!("zeros n={n}"), vec![0u8; n]));
        rows.push((format!("255s n={n}"), vec![255u8; n]));
        rows.push((
            format!("ramp n={n}"),
            (0..n).map(|i| (i % 256) as u8).collect(),
        ));
        rows.push((
            format!("last-only n={n}"),
            (0..n).map(|i| if i + 1 == n { 7 } else { 0 }).collect(),
        ));
        // Random sparsity levels, from a few nonzeros per group to fully dense.
        for density in [1u64, 3, 10, 40, 120, 255, 256] {
            let v = (0..n)
                .map(|_| {
                    if (rng.next_u64() % 256) < density {
                        (rng.next_u64() % 255 + 1) as u8
                    } else {
                        0
                    }
                })
                .collect();
            rows.push((format!("random n={n} density={density}/256"), v));
        }
        // Clustered: nonzeros in runs, with small values (narrow widths).
        let v = (0..n)
            .map(|i| if (i / 37) % 5 == 0 { (i % 7) as u8 } else { 0 })
            .collect();
        rows.push((format!("clustered n={n}"), v));
    }
    rows
}

struct RoundTrip<'a>(&'a [(String, Vec<u8>)]);
impl CodecVisitor for RoundTrip<'_> {
    fn visit<C: LabCodec>(&mut self, codec: &C) {
        for (what, values) in self.0 {
            check_row(codec, values, what);
        }
    }
}

#[test]
fn every_lab_codec_round_trips_synthetic_rows() {
    let rows = synthetic_rows();
    for entry in LabEntry::all() {
        entry.accept(&mut RoundTrip(&rows));
    }
}

#[test]
fn names_are_unique_and_parse_back() {
    let all = LabEntry::all();
    let names: Vec<String> = all.iter().map(|e| e.name()).collect();
    for (i, n) in names.iter().enumerate() {
        assert!(!names[..i].contains(n), "duplicate name {n}");
        assert_eq!(LabEntry::from_name(n), Some(all[i]));
        assert_eq!(LabEntry::from_name(&n.to_lowercase()), Some(all[i]));
    }
    assert!(names.contains(&"ParkerHybridRepro".to_string()));
    assert_eq!(LabEntry::from_name("nope"), None);
}

#[test]
fn hybrid_hand_computed_sizes() {
    let c = ParkerHybridRepro::unlimited();
    // 512 values = 2 groups. Group 0: one nonzero (value 200 at 17) → sparse, 1 pair.
    // Group 1: all 3s → dense at width 2 = 2 × 16 words = 64 B.
    let mut v = vec![0u8; 512];
    v[17] = 200;
    for x in &mut v[256..] {
        *x = 3;
    }
    let row = c.encode(&v);
    assert_eq!(row.headers(), &[9, 2]); // 8 + 1 pair; width 2
    let p = c.parts(&row);
    assert_eq!(p.meta, 2 * 4 + 2); // two u32 offsets + two header bytes
    assert_eq!(p.sparse, 2);
    assert_eq!(p.dense, 64);
    check_row(&c, &v, "hand");

    // Tie rule: sparse only when STRICTLY smaller. Width 1 dense = 32 B; 16 pairs = 32 B
    // → dense. 15 pairs = 30 B → sparse.
    let mut t = vec![0u8; 256];
    for i in 0..16 {
        t[i * 3] = 1;
    }
    assert_eq!(c.encode(&t).headers(), &[1]);
    t[0] = 0;
    assert_eq!(c.encode(&t).headers(), &[8 + 15]);

    // Mask variant: the 2-byte mask counts, so 15 pairs (30 + 2 = 32 B) is a tie → dense.
    let m = HybridMask::unlimited();
    let row = m.encode(&t);
    assert_eq!(row.headers(), &[1]);
    t[3] = 0; // 14 pairs: 28 + 2 = 30 < 32 → sparse
    let row = m.encode(&t);
    assert_eq!(row.headers(), &[8 + 14]);
    assert_eq!(m.parts(&row).meta, 4 + 1 + 2); // offset + header + mask word
    check_row(&m, &t, "mask hand");
    check_row(
        &HybridMaskBranchless::unlimited(),
        &t,
        "mask+branchless hand",
    );
}

#[test]
fn sparse_threshold_limits_pairs() {
    let mut v = vec![0u8; 256];
    for i in 0..5 {
        v[i * 50] = 255; // 5 pairs (10 B) vs dense width 8 (256 B)
    }
    let headers = |t: usize| ParkerHybridRepro::with_sparse_max(t).encode(&v).headers()[0];
    assert_eq!(headers(0), 8); // never sparse
    assert_eq!(headers(4), 8); // 5 > 4 → dense
    assert_eq!(headers(5), 8 + 5);
    assert_eq!(headers(usize::MAX), 8 + 5);
    // T = 0 has exactly SimdBp256's payload (same widths, same packing) plus offsets
    // and 1-byte headers instead of SIMDBP's metablock headers.
    let mut rng = SplitMix64::new(9);
    let r: Vec<u8> = (0..5000)
        .map(|_| {
            if rng.below(4) == 0 {
                rng.below(256) as u8
            } else {
                0
            }
        })
        .collect();
    let simd = codecs::lab::basic::LabSimdBp256::default();
    let s = simd.encode(&r);
    let h = ParkerHybridRepro::with_sparse_max(0);
    let hr = h.encode(&r);
    assert_eq!(h.parts(&hr).dense, simd.parts(&s).dense);
    assert_eq!(h.parts(&hr).sparse, 0);
}

#[test]
fn pfor_is_never_bigger_than_hybrid_payload() {
    let mut rng = SplitMix64::new(5);
    for density in [2usize, 8, 30, 100, 200] {
        let v: Vec<u8> = (0..20_000)
            .map(|_| {
                if rng.below(256) < density {
                    rng.below(256) as u8
                } else {
                    0
                }
            })
            .collect();
        let p = PFor256.parts(&PFor256.encode(&v));
        let h = ParkerHybridRepro::unlimited();
        let hp = h.parts(&h.encode(&v));
        assert!(
            p.dense + p.sparse <= hp.dense + hp.sparse,
            "density {density}: pfor {p:?} hybrid {hp:?}"
        );
    }
}

#[test]
fn raw_size_is_one_byte_per_value() {
    let v = vec![9u8; 1234];
    assert_eq!(LabRaw.stored_bytes(&LabRaw.encode(&v)), 1234);
}

#[test]
fn lower_bound_is_exported_and_correct() {
    let pairs: Vec<u16> = [3u16, 16, 17, 40, 255].iter().map(|&p| p | 0x700).collect();
    assert_eq!(lower_bound_pos(&pairs, 0), 0);
    assert_eq!(lower_bound_pos(&pairs, 16), 1);
    assert_eq!(lower_bound_pos(&pairs, 18), 3);
    assert_eq!(lower_bound_pos(&pairs, 256), 5);
}

fn smoke_prefix() -> Option<PathBuf> {
    let prefix = std::env::var("GRID_SMOKE_PREFIX").unwrap_or_else(|_| {
        format!(
            "{}/data/smoke_128_8",
            std::env::var("HOME").unwrap_or_default()
        )
    });
    let blocks = PathBuf::from(format!("{prefix}._blocks.bin"));
    if blocks.exists() {
        Some(PathBuf::from(prefix))
    } else {
        assert!(
            std::env::var("GRID_SMOKE_REQUIRE").as_deref() != Ok("1"),
            "smoke grid {} missing and GRID_SMOKE_REQUIRE=1",
            blocks.display()
        );
        eprintln!("SKIPPED: smoke grid {} not found", blocks.display());
        None
    }
}

#[test]
fn every_lab_codec_round_trips_every_smoke_row() {
    let Some(prefix) = smoke_prefix() else {
        return;
    };
    for level in ["_blocks.bin", "_superblocks.bin"] {
        let g = Grid::open(&PathBuf::from(format!("{}.{level}", prefix.display()))).unwrap();
        let rows: Vec<(String, Vec<u8>)> = (0..g.n_terms())
            .map(|t| (format!("smoke{level} term {t}"), g.row(t).to_vec()))
            .collect();
        for entry in LabEntry::all() {
            entry.accept(&mut RoundTrip(&rows));
        }
    }
}

/// I2: the window index costs exactly 16 bytes per sparse group with more than T pairs,
/// and windows still decode right (the general round-trip tests cover every window too).
#[test]
fn window_index_size_is_16_bytes_per_indexed_group() {
    use codecs::lab::hybrid::HybridCompact;
    // Group 0: 3 pairs; group 1: 40 pairs; group 2: dense; group 3: empty; group 4: 9 pairs.
    let mut v = vec![0u8; 5 * 256];
    for i in [3, 100, 250] {
        v[i] = 7;
    }
    for i in 0..40 {
        v[256 + i * 6] = (i + 1) as u8;
    }
    for x in &mut v[512..768] {
        *x = 200;
    }
    for i in 0..9 {
        v[1024 + i * 25] = 9;
    }
    let base = HybridCompact::<true>;
    let b = base.parts(&base.encode(&v)).total();
    let sizes = [
        (
            HybridCompact::<true, 0>
                .parts(&HybridCompact::<true, 0>.encode(&v))
                .total(),
            3,
        ),
        (
            HybridCompact::<true, 4>
                .parts(&HybridCompact::<true, 4>.encode(&v))
                .total(),
            2,
        ),
        (
            HybridCompact::<true, 8>
                .parts(&HybridCompact::<true, 8>.encode(&v))
                .total(),
            2,
        ),
        (
            HybridCompact::<true, 16>
                .parts(&HybridCompact::<true, 16>.encode(&v))
                .total(),
            1,
        ),
        (
            HybridCompact::<true, 32>
                .parts(&HybridCompact::<true, 32>.encode(&v))
                .total(),
            1,
        ),
    ];
    for (s, indexed) in sizes {
        assert_eq!(s, b + 16 * indexed);
    }
    check_row(&HybridCompact::<true, 0>, &v, "I2 shapes T0");
    check_row(&HybridCompact::<true, 16>, &v, "I2 shapes T16");
}
