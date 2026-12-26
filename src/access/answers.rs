//! FROZEN known-good answers of the timing replay, and the dense SIMDBP times that every
//! new format is compared with.
//!
//! A hash covers every superblock bound and every document score of every query. It depends
//! on the data, the queries and the selection, not on the layout. For `bp_spladev3` all
//! five layouts timed on the full query set gave the same hash in each cell (run of
//! 2026-12-25, `~/lsp-work/results/sim/timing.log`).
//!
//! The SIMDBP times are the medians of four separate runs of `bs1_access night` on
//! 2026-12-25: 413.6 to 425.8 us (A) and 260.1 to 261.7 us (C). An earlier build of the same
//! reader gave 438.6 and 267.1, so a format within about 6 % of the target is borderline.
//! Only 64/1 is timed at night, so the other geometries have no time here.

/// The answer of one dataset, geometry and config.
#[derive(Clone, Copy, Debug)]
pub struct Answer {
    pub dataset: &'static str,
    pub docs: u32,
    pub queries: usize,
    pub sb: u32,
    pub config: &'static str,
    pub hash: u64,
    /// Median us per query of dense SIMDBP, both reads, measured by this harness.
    pub simdbp_median_us: Option<f64>,
}

/// A format fits if its median is at most this many times dense SIMDBP's.
pub const TARGET: f64 = 1.10;

const fn full(sb: u32, config: &'static str, hash: u64, us: Option<f64>) -> Answer {
    Answer {
        dataset: "bp_spladev3",
        docs: 8_841_823,
        queries: 6980,
        sb,
        config,
        hash,
        simdbp_median_us: us,
    }
}

/// The smoke CIFF of the tests and the dry run (`tests/data/bs1_smoke.*`); no speed target.
/// All six layouts gave this hash on 2026-12-25.
const fn smoke(config: &'static str) -> Answer {
    Answer {
        dataset: "smoke4",
        docs: 520,
        queries: 5,
        sb: 64,
        config,
        hash: 0xe9de_72cc_86ef_56a7,
        simdbp_median_us: None,
    }
}

pub const ANSWERS: &[Answer] = &[
    full(32, "A", 0x8d6b_d432_30d8_be18, None),
    full(32, "C", 0xbbc6_7b94_73b7_a423, None),
    full(64, "A", 0xe7d6_1dc3_5338_e467, Some(425.3)),
    full(64, "C", 0xa551_c5cf_3b52_3d46, Some(260.3)),
    full(128, "A", 0xe3b0_544f_c877_754e, None),
    full(128, "C", 0x5ea1_c18d_af19_a424, None),
    smoke("A"),
    smoke("C"),
];

pub fn find(dataset: &str, sb: u32, config: &str) -> Option<&'static Answer> {
    ANSWERS
        .iter()
        .find(|a| (a.dataset, a.sb, a.config) == (dataset, sb, config))
}
