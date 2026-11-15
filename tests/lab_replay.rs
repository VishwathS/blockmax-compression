//! Iteration K: `LabCodec::decode_group` / `prefetch_group` and the trace replay
//! (`codecs::lab::replay`).
//!
//! - For EVERY lab codec, on rows of many shapes and lengths (including rows shorter than one
//!   group and a partial last group), `decode_group(g)` must equal the matching 256 values of
//!   `decode_all` (zeros past the end), for every group and one past the last;
//!   `prefetch_group` must not panic anywhere.
//! - For every codec, every policy (window / group / adaptive) with and without prefetch must
//!   give the reference checksum on synthetic traces (sorted windows, clustered and spread),
//!   so a cursor that serves stale or wrong values fails.

use codecs::lab::replay::{self, Policy, Record};
use codecs::lab::{CodecVisitor, GROUP, LabCodec, LabEntry, SplitMix64};

fn rows() -> Vec<Vec<u8>> {
    let mut rng = SplitMix64::new(2026);
    let mut out = Vec::new();
    for &n in &[1usize, 15, 16, 255, 256, 257, 4096, 256 * 37 + 100] {
        // densities: empty, very sparse, sparse, medium, dense; plus mixed by group
        for density in [0u64, 2, 30, 300, 1000] {
            out.push(
                (0..n)
                    .map(|_| {
                        if rng.below(1000) < density as usize {
                            (rng.below(255) + 1) as u8
                        } else {
                            0
                        }
                    })
                    .collect(),
            );
        }
        out.push(
            (0..n)
                .map(|i| match (i / 256) % 4 {
                    0 => 0,
                    1 => {
                        if rng.below(100) == 0 {
                            200
                        } else {
                            0
                        }
                    }
                    2 => (rng.below(16)) as u8,
                    _ => rng.below(256) as u8,
                })
                .collect(),
        );
    }
    out
}

struct GroupCheck<'a>(&'a [Vec<u8>]);

impl CodecVisitor for GroupCheck<'_> {
    fn visit<C: LabCodec>(&mut self, codec: &C) {
        for (ri, values) in self.0.iter().enumerate() {
            let row = codec.encode(values);
            let mut all = vec![0u16; values.len()];
            codec.decode_all(&row, &mut all);
            let n_groups = values.len().div_ceil(GROUP);
            let mut buf = [0xFFFFu16; GROUP];
            for g in 0..=n_groups {
                codec.prefetch_group(&row, g);
                codec.prefetch_group(&row, g + 1000);
                if g == n_groups {
                    continue; // past the end: only prefetch is defined there
                }
                buf.fill(0xFFFF);
                codec.decode_group(&row, g, &mut buf);
                for (k, &got) in buf.iter().enumerate() {
                    let want = all.get(g * GROUP + k).copied().unwrap_or(0);
                    assert_eq!(
                        got,
                        want,
                        "{} row {ri} (n {}) group {g} k {k}",
                        codec.name(),
                        values.len()
                    );
                }
            }
        }
    }
}

#[test]
fn decode_group_matches_decode_all_for_every_codec() {
    let rs = rows();
    for e in LabEntry::all() {
        e.accept(&mut GroupCheck(&rs));
    }
}

struct ReplayCheck<'a> {
    rows: &'a [Vec<u8>],
    recs: &'a [Record],
}

impl CodecVisitor for ReplayCheck<'_> {
    fn visit<C: LabCodec>(&mut self, codec: &C) {
        let enc: Vec<C::Row> = self.rows.iter().map(|v| codec.encode(v)).collect();
        let vals: Vec<&[u8]> = self.rows.iter().map(|r| &r[..]).collect();
        // term id t -> row t
        let qs = replay::prepare(self.recs, |t| Some(usize::from(t)));
        let want = replay::reference_checksum(&vals, &qs);
        assert_ne!(want, 0, "test data should not be all zero");
        for p in Policy::ALL {
            for pf in [false, true] {
                let (got, ns) = replay::replay(codec, &enc, &qs, p, pf);
                assert_eq!(ns.len(), qs.len());
                assert_eq!(got, want, "{} {} pf={pf}", codec.name(), p.name());
            }
        }
        // a subset of terms (like the per-bin passes)
        let qs = replay::prepare(self.recs, |t| t.is_multiple_of(2).then_some(usize::from(t)));
        let want = replay::reference_checksum(&vals, &qs);
        for p in Policy::ALL {
            let (got, _) = replay::replay(codec, &enc, &qs, p, true);
            assert_eq!(got, want, "{} {} subset", codec.name(), p.name());
        }
    }
}

#[test]
fn every_policy_gives_the_reference_checksum_for_every_codec() {
    let mut rng = SplitMix64::new(7);
    let n: usize = 256 * 40 + 77; // partial last group
    let n_windows = n.div_ceil(16);
    // 6 terms with different densities
    let rows: Vec<Vec<u8>> = [3usize, 20, 100, 400, 900, 50]
        .iter()
        .map(|&d| {
            (0..n)
                .map(|_| {
                    if rng.below(1000) < d {
                        (rng.below(255) + 1) as u8
                    } else {
                        0
                    }
                })
                .collect()
        })
        .collect();
    let mut recs = Vec::new();
    for q in 0..12u32 {
        let mut windows: Vec<u32> = match q % 4 {
            0 => (0..n_windows as u32).collect(), // everything
            1 => (0..n_windows as u32).filter(|w| w % 16 < 4).collect(), // clustered
            2 => (0..60).map(|_| rng.below(n_windows) as u32).collect(), // spread
            _ => vec![0, 15, 16, 17, 31, n_windows as u32 - 1], // group edges + last
        };
        windows.sort_unstable();
        windows.dedup();
        let terms: Vec<u16> = (0..6u16)
            .filter(|t| !(q as u16 + t).is_multiple_of(3))
            .collect();
        recs.push(Record {
            query: q,
            leftover: false,
            terms,
            windows,
        });
    }
    // round trip through the file format, as the bench reads it
    let (_, recs) = replay::parse(&replay::write(12, &recs)).unwrap();
    for e in LabEntry::all() {
        e.accept(&mut ReplayCheck {
            rows: &rows,
            recs: &recs,
        });
    }
}
