//! `codec_lab`: the lab bench for block-max codec ideas (see `src/lab/mod.rs`).
//!
//! ```text
//! codec_lab --blocks <prefix>._blocks.bin --superblocks <prefix>._superblocks.bin \
//!           --queries <prefix>._queries.bin --out ~/lsp-work/results/<name> \
//!           [--codecs f2|all|Name,Name,...] [--pool 32] [--samples 200000] [--reps 5]
//!           [--seed 42] [--check-windows 64] [--max-terms N] [--no-speed]
//! ```
//!
//! 1. **Scan** (every term, both levels): bins each term by its list length (= nonzero
//!    block maxes, power-of-two bins), encodes both its block row and its superblock row
//!    with every codec, checks the round trip (whole row + `--check-windows` random
//!    windows + the first/last window), and adds up sizes per (level, codec, bin).
//!    It also gathers the offline numbers for idea (e) "use the superblock max as every
//!    block's bound" and checks that each superblock max equals the max of its 16 blocks.
//! 2. **Speed** (blocks level, per bin): picks up to `--pool` terms of the bin, weighted
//!    by how many dev queries use them (uniform if no query uses any term of the bin),
//!    draws `--samples` (term, window) pairs (term ∝ query count, window uniform: column
//!    `ns_window`; window uniform among the term's NONZERO windows: `ns_window_nz`),
//!    and times `decode_window` over them in random order (no caching between calls).
//!    Also times whole-row decode of the pool's block rows and superblock rows
//!    (`ns_value_full`). Median of `--reps` after one warm-up pass.
//!
//! Outputs (refuses to overwrite): `<out>.csv` (one row per level × codec × bin, plus
//! bin `ALL`), `<out>_bins.csv`, `<out>_sbbound.csv`, `<out>.md` (summary),
//! `<out>_terms.csv` (stored bytes per term × codec × level, for H4), `<out>_runs.csv`
//! (every speed run, `--speed-runs N`, default 1; the other files hold the median).
//! SimdBp256 and ParkerHybridRepro are always added as controls (I3).
//!
//! Run it pinned and niced: `nice -n 10 taskset -c 2 target/release/examples/codec_lab ...`

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::File;
use std::hint::black_box;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use codecs::grid::{Grid, QueryTerms};
use codecs::lab::{
    CodecVisitor, LabCodec, LabEntry, Parts, SplitMix64, WINDOW, WeightedPicker, bin_edges, bin_of,
    num_windows, weighted_sample_without_replacement,
};

const N_BINS: usize = 32;
const LEVELS: [&str; 2] = ["blocks", "superblocks"];

struct Opts {
    blocks: PathBuf,
    superblocks: PathBuf,
    queries: PathBuf,
    out: PathBuf,
    codecs: Vec<LabEntry>,
    pool: usize,
    samples: usize,
    reps: usize,
    seed: u64,
    check_windows: usize,
    max_terms: Option<usize>,
    speed: bool,
    /// I3: the speed phase is measured this many times (interleaved per bin); the CSVs
    /// report the median, `<out>_runs.csv` every run.
    speed_runs: usize,
}

fn parse_args(args: &[String]) -> Result<Opts, String> {
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    let mut speed = true;
    let mut it = args.iter();
    while let Some(key) = it.next() {
        if key == "--no-speed" {
            speed = false;
            continue;
        }
        let name = key
            .strip_prefix("--")
            .ok_or(format!("unexpected argument {key:?}"))?;
        let value = it.next().ok_or(format!("--{name} needs a value"))?;
        if map.insert(name.to_string(), value.clone()).is_some() {
            return Err(format!("--{name} given twice"));
        }
    }
    let mut take = |k: &str| map.remove(k);
    let path =
        |v: Option<String>, k: &str| v.map(PathBuf::from).ok_or(format!("--{k} is required"));
    let blocks = path(take("blocks"), "blocks")?;
    let superblocks = path(take("superblocks"), "superblocks")?;
    let queries = path(take("queries"), "queries")?;
    let out = path(take("out"), "out")?;
    let num = |v: Option<String>, k: &str, d: usize| -> Result<usize, String> {
        v.map_or(Ok(d), |s| {
            s.parse().map_err(|_| format!("--{k}: not a number: {s}"))
        })
    };
    let pool = num(take("pool"), "pool", 32)?;
    let samples = num(take("samples"), "samples", 200_000)?;
    let reps = num(take("reps"), "reps", 5)?;
    let seed = num(take("seed"), "seed", 42)? as u64;
    let check_windows = num(take("check-windows"), "check-windows", 64)?;
    let speed_runs = num(take("speed-runs"), "speed-runs", 1)?;
    let max_terms = take("max-terms")
        .map(|s| {
            s.parse()
                .map_err(|_| format!("--max-terms: not a number: {s}"))
        })
        .transpose()?;
    let mut codecs: Vec<LabEntry> = match take("codecs").as_deref() {
        None | Some("f2") => LabEntry::f2(),
        Some("all") => LabEntry::all(),
        Some(list) => list
            .split(',')
            .map(|n| LabEntry::from_name(n.trim()).ok_or(format!("unknown codec {n:?}")))
            .collect::<Result<_, _>>()?,
    };
    if let Some(k) = map.keys().next() {
        return Err(format!("unknown option --{k}"));
    }
    if reps == 0 || pool == 0 || samples == 0 || speed_runs == 0 {
        return Err("--reps, --pool, --samples and --speed-runs must be at least 1".into());
    }
    // I3: every run carries the two controls (added in front if missing).
    for control in [LabEntry::ParkerHybridRepro, LabEntry::SimdBp256] {
        if !codecs.contains(&control) {
            codecs.insert(0, control);
        }
    }
    Ok(Opts {
        blocks,
        superblocks,
        queries,
        out,
        codecs,
        pool,
        samples,
        reps,
        seed,
        check_windows,
        max_terms,
        speed,
        speed_runs,
    })
}

// ---------------------------------------------------------------------------------
// Scan: sizes + round-trip checks
// ---------------------------------------------------------------------------------

#[derive(Clone, Copy, Default)]
struct SizeAcc {
    terms: u64,
    values: u64,
    nonzeros: u64,
    parts: Parts,
}

impl SizeAcc {
    fn add(&mut self, values: usize, nonzeros: u64, p: Parts) {
        self.terms += 1;
        self.values += values as u64;
        self.nonzeros += nonzeros;
        self.parts.meta += p.meta;
        self.parts.dense += p.dense;
        self.parts.sparse += p.sparse;
    }
}

/// Encodes one row with one codec, checks the round trip, returns its parts.
struct ScanOne<'a> {
    values: &'a [u8],
    check_windows: usize,
    rng: &'a mut SplitMix64,
    decoded: &'a mut Vec<u16>,
    parts: Parts,
    what: String,
}

impl CodecVisitor for ScanOne<'_> {
    fn visit<C: LabCodec>(&mut self, codec: &C) {
        let row = codec.encode(self.values);
        self.parts = codec.parts(&row);
        let n = self.values.len();
        self.decoded.resize(n, 0);
        codec.decode_all(&row, self.decoded);
        if let Some(i) = (0..n).find(|&i| self.decoded[i] != u16::from(self.values[i])) {
            panic!("{} {}: decode_all differs at {i}", codec.name(), self.what);
        }
        let nw = num_windows(n);
        if nw == 0 {
            return;
        }
        let mut out = [0u16; WINDOW];
        let mut check = |w: usize| {
            out.fill(0xFFFF);
            codec.decode_window(&row, w, &mut out);
            for (j, &o) in out.iter().enumerate() {
                let want = self.values.get(w * WINDOW + j).map_or(0, |&v| u16::from(v));
                assert_eq!(
                    o,
                    want,
                    "{} {}: window {w} slot {j}",
                    codec.name(),
                    self.what
                );
            }
        };
        check(0);
        check(nw - 1);
        for _ in 0..self.check_windows {
            check(self.rng.below(nw));
        }
    }
}

/// Offline numbers for idea (e), per bin.
#[derive(Clone, Copy, Default)]
struct SbBound {
    terms: u64,
    blocks: u64,
    nonzero_blocks: u64,
    zero_blocks: u64,
    zero_blocks_in_nonzero_sb: u64,
    ratio_sum: f64, // Σ sb/b over nonzero blocks
    sb_sum_over_nonzero: u64,
    b_sum: u64,
    sb_mismatch: u64, // superblock max != max of its blocks (should be 0)
}

// ---------------------------------------------------------------------------------
// Speed
// ---------------------------------------------------------------------------------

#[derive(Clone, Copy, Default)]
struct Speed {
    ns_window: f64,
    ns_window_nz: f64,
    ns_value_full_blocks: f64,
    ns_value_full_sb: f64,
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    let m = v.len() / 2;
    if v.len() % 2 == 1 {
        v[m]
    } else {
        (v[m - 1] + v[m]) / 2.0
    }
}

struct SpeedOne<'a> {
    block_rows: &'a [Vec<u8>],
    sb_rows: &'a [Vec<u8>],
    samples_any: &'a [(u32, u32)],
    samples_nz: &'a [(u32, u32)],
    reps: usize,
    result: Speed,
}

impl SpeedOne<'_> {
    fn time_windows<C: LabCodec>(&self, codec: &C, rows: &[C::Row], samples: &[(u32, u32)]) -> f64 {
        let mut out = [0u16; WINDOW];
        let mut run = || {
            let t = Instant::now();
            for &(r, w) in samples {
                codec.decode_window(&rows[r as usize], w as usize, &mut out);
                black_box(&mut out);
            }
            t.elapsed().as_nanos() as f64 / samples.len() as f64
        };
        run(); // warm-up
        median((0..self.reps).map(|_| run()).collect())
    }

    fn time_full<C: LabCodec>(&self, codec: &C, rows: &[C::Row]) -> f64 {
        let total: usize = rows.iter().map(|r| codec.len(r)).sum();
        let mut buf = vec![0u16; rows.iter().map(|r| codec.len(r)).max().unwrap_or(0)];
        let mut run = || {
            let t = Instant::now();
            for r in rows {
                let n = codec.len(r);
                codec.decode_all(r, &mut buf[..n]);
                black_box(&mut buf);
            }
            t.elapsed().as_nanos() as f64 / total.max(1) as f64
        };
        run();
        median((0..self.reps).map(|_| run()).collect())
    }
}

impl CodecVisitor for SpeedOne<'_> {
    fn visit<C: LabCodec>(&mut self, codec: &C) {
        let rows: Vec<C::Row> = self.block_rows.iter().map(|v| codec.encode(v)).collect();
        // Cheap sanity check that the timed rows decode right.
        let mut out = [0u16; WINDOW];
        for &(r, w) in self.samples_nz.iter().take(1000) {
            codec.decode_window(&rows[r as usize], w as usize, &mut out);
            let src = &self.block_rows[r as usize];
            for (j, &o) in out.iter().enumerate() {
                let want = src
                    .get(w as usize * WINDOW + j)
                    .map_or(0, |&v| u16::from(v));
                assert_eq!(o, want, "{}: speed-pool window mismatch", codec.name());
            }
        }
        self.result.ns_window = self.time_windows(codec, &rows, self.samples_any);
        self.result.ns_window_nz = self.time_windows(codec, &rows, self.samples_nz);
        self.result.ns_value_full_blocks = self.time_full(codec, &rows);
        drop(rows);
        let sb: Vec<C::Row> = self.sb_rows.iter().map(|v| codec.encode(v)).collect();
        self.result.ns_value_full_sb = self.time_full(codec, &sb);
    }
}

// ---------------------------------------------------------------------------------
// main
// ---------------------------------------------------------------------------------

fn create_new(path: &Path) -> Result<File, String> {
    File::create_new(path).map_err(|e| format!("can't create {} (exists?): {e}", path.display()))
}

fn with_suffix(out: &Path, suffix: &str) -> PathBuf {
    PathBuf::from(format!("{}{suffix}", out.display()))
}

fn run(o: Opts) -> Result<(), String> {
    let started = Instant::now();
    let outputs = [
        "_bins.csv",
        "_sbbound.csv",
        ".csv",
        ".md",
        "_terms.csv",
        "_runs.csv",
    ]
    .map(|s| with_suffix(&o.out, s));
    for p in &outputs {
        if p.exists() {
            return Err(format!(
                "{} already exists; pick a new --out (never overwritten)",
                p.display()
            ));
        }
    }
    let gb = Grid::open(&o.blocks).map_err(|e| e.to_string())?;
    let gs = Grid::open(&o.superblocks).map_err(|e| e.to_string())?;
    let q = QueryTerms::read(&o.queries).map_err(|e| e.to_string())?;
    if gb.n_terms() != gs.n_terms() || gs.n_blocks() != gb.n_blocks().div_ceil(WINDOW) {
        return Err(format!(
            "grids don't match: blocks {}×{}, superblocks {}×{} (expected ceil(blocks/16) superblocks)",
            gb.n_terms(),
            gb.n_blocks(),
            gs.n_terms(),
            gs.n_blocks()
        ));
    }
    let n_terms = o.max_terms.map_or(gb.n_terms(), |m| m.min(gb.n_terms()));
    let names: Vec<String> = o.codecs.iter().map(|e| e.name()).collect();
    eprintln!("codec_lab: {n_terms} terms, codecs {names:?}");

    // ---- scan ----
    let nc = o.codecs.len();
    let mut sizes = vec![[[SizeAcc::default(); N_BINS]; 2]; nc];
    let mut sbb = [SbBound::default(); N_BINS];
    let mut term_bin = vec![0usize; n_terms];
    // Per term: (block nonzeros, [codec][level] stored bytes), for `<out>_terms.csv` (H4).
    let mut term_bytes: Vec<(u64, Vec<[u64; 2]>)> = Vec::with_capacity(n_terms);
    let mut nz_windows_per_bin = [0u64; N_BINS];
    let mut windows_per_bin = [0u64; N_BINS];
    let mut rng = SplitMix64::new(o.seed);
    let mut decoded = Vec::new();
    gb.advise_sequential();
    gs.advise_sequential();
    let scan_start = Instant::now();
    for (t, term_bin_t) in term_bin.iter_mut().enumerate() {
        let brow = gb.row(t);
        let srow = gs.row(t);
        let nz = brow.iter().filter(|&&v| v != 0).count() as u64;
        let sb_nz = srow.iter().filter(|&&v| v != 0).count() as u64;
        let bin = bin_of(nz);
        *term_bin_t = bin;
        nz_windows_per_bin[bin] += sb_nz;
        windows_per_bin[bin] += srow.len() as u64;

        // (e) superblock max as the bound of each block.
        let e = &mut sbb[bin];
        e.terms += 1;
        for (j, win) in brow.chunks(WINDOW).enumerate() {
            let s = srow[j];
            if win.iter().copied().max().unwrap_or(0) != s {
                e.sb_mismatch += 1;
            }
            for &b in win {
                e.blocks += 1;
                if b > 0 {
                    e.nonzero_blocks += 1;
                    e.ratio_sum += f64::from(s) / f64::from(b);
                    e.sb_sum_over_nonzero += u64::from(s);
                    e.b_sum += u64::from(b);
                } else {
                    e.zero_blocks += 1;
                    if s > 0 {
                        e.zero_blocks_in_nonzero_sb += 1;
                    }
                }
            }
        }

        let mut this_term = vec![[0u64; 2]; nc];
        for (ci, entry) in o.codecs.iter().enumerate() {
            for (li, (values, level_nz)) in [(brow, nz), (srow, sb_nz)].into_iter().enumerate() {
                let mut v = ScanOne {
                    values,
                    check_windows: o.check_windows,
                    rng: &mut rng,
                    decoded: &mut decoded,
                    parts: Parts::default(),
                    what: format!("{} term {t}", LEVELS[li]),
                };
                entry.accept(&mut v);
                sizes[ci][li][bin].add(values.len(), level_nz, v.parts);
                this_term[ci][li] = v.parts.total() as u64;
            }
        }
        term_bytes.push((nz, this_term));
        gb.release_row(t);
        gs.release_row(t);
        if t % 2000 == 0 {
            eprintln!(
                "  scan: term {t}/{n_terms}, {:.0} s",
                scan_start.elapsed().as_secs_f64()
            );
        }
    }
    let scan_secs = scan_start.elapsed().as_secs_f64();
    eprintln!("scan done in {scan_secs:.1} s");

    // Query occurrences per term and per bin.
    let occ = |t: usize| f64::from(*q.occurrences.get(&(t as u32)).unwrap_or(&0));
    let mut bin_occ = [0f64; N_BINS];
    let mut bin_query_terms = [0u64; N_BINS];
    for t in 0..n_terms {
        if occ(t) > 0.0 {
            bin_occ[term_bin[t]] += occ(t);
            bin_query_terms[term_bin[t]] += 1;
        }
    }

    // ---- speed ----
    let mut speed: Vec<[Option<Speed>; N_BINS]> = vec![[None; N_BINS]; nc];
    // I3: every run's numbers, per (codec, bin).
    let mut speed_runs: Vec<Vec<Vec<Speed>>> = vec![vec![Vec::new(); N_BINS]; nc];
    let mut pool_info: [(usize, &str); N_BINS] = [(0, ""); N_BINS];
    let speed_start = Instant::now();
    if o.speed {
        for bin in 0..N_BINS {
            let members: Vec<usize> = (0..n_terms).filter(|&t| term_bin[t] == bin).collect();
            if members.is_empty() {
                continue;
            }
            let any_query = members.iter().any(|&t| occ(t) > 0.0);
            let cand: Vec<usize> = if any_query {
                members.iter().copied().filter(|&t| occ(t) > 0.0).collect()
            } else {
                members.clone()
            };
            let w: Vec<f64> = cand
                .iter()
                .map(|&t| if any_query { occ(t) } else { 1.0 })
                .collect();
            let picked = weighted_sample_without_replacement(&w, o.pool, &mut rng);
            let pool_terms: Vec<usize> = picked.iter().map(|&i| cand[i]).collect();
            let pool_w: Vec<f64> = picked.iter().map(|&i| w[i]).collect();
            pool_info[bin] = (
                pool_terms.len(),
                if any_query { "query" } else { "uniform" },
            );
            let block_rows: Vec<Vec<u8>> = pool_terms.iter().map(|&t| gb.row(t).to_vec()).collect();
            let sb_rows: Vec<Vec<u8>> = pool_terms.iter().map(|&t| gs.row(t).to_vec()).collect();
            for &t in &pool_terms {
                gb.release_row(t);
                gs.release_row(t);
            }
            let nz_windows: Vec<Vec<u32>> = sb_rows
                .iter()
                .map(|r| {
                    (0..r.len() as u32)
                        .filter(|&j| r[j as usize] != 0)
                        .collect()
                })
                .collect();
            let picker = WeightedPicker::new(&pool_w);
            let samples_any: Vec<(u32, u32)> = (0..o.samples)
                .map(|_| {
                    let r = picker.pick(&mut rng);
                    (r as u32, rng.below(num_windows(block_rows[r].len())) as u32)
                })
                .collect();
            // Nonzero windows: every pool term has at least one (bin >= 1).
            let samples_nz: Vec<(u32, u32)> = if bin == 0 {
                Vec::new()
            } else {
                (0..o.samples)
                    .map(|_| {
                        let r = picker.pick(&mut rng);
                        let l = &nz_windows[r];
                        (r as u32, l[rng.below(l.len())])
                    })
                    .collect()
            };
            // I3: runs interleaved (run 1: all codecs, run 2: all codecs, ...).
            for _run in 0..o.speed_runs {
                for (ci, entry) in o.codecs.iter().enumerate() {
                    let mut v = SpeedOne {
                        block_rows: &block_rows,
                        sb_rows: &sb_rows,
                        samples_any: &samples_any,
                        samples_nz: if samples_nz.is_empty() {
                            &samples_any
                        } else {
                            &samples_nz
                        },
                        reps: o.reps,
                        result: Speed::default(),
                    };
                    entry.accept(&mut v);
                    speed_runs[ci][bin].push(v.result);
                }
            }
            for ci in 0..nc {
                let r = &speed_runs[ci][bin];
                let med = |f: fn(&Speed) -> f64| median(r.iter().map(f).collect());
                speed[ci][bin] = Some(Speed {
                    ns_window: med(|x| x.ns_window),
                    ns_window_nz: med(|x| x.ns_window_nz),
                    ns_value_full_blocks: med(|x| x.ns_value_full_blocks),
                    ns_value_full_sb: med(|x| x.ns_value_full_sb),
                });
            }
            eprintln!(
                "  speed: bin {bin} ({} pool terms, {}) done, {:.0} s",
                pool_terms.len(),
                pool_info[bin].1,
                speed_start.elapsed().as_secs_f64()
            );
        }
    }
    let speed_secs = speed_start.elapsed().as_secs_f64();

    // ---- outputs ----
    let used_bins: Vec<usize> = (0..N_BINS).filter(|&b| sbb[b].terms > 0).collect();
    let fmt_opt = |x: Option<f64>| x.map_or(String::new(), |v| format!("{v:.3}"));

    // bins
    let mut f = create_new(&outputs[0])?;
    let mut s = String::from(
        "bin,lo,hi,terms,nonzeros,raw_bytes_blocks,raw_bytes_superblocks,query_terms,query_occurrences,nonzero_windows,windows,frac_nonzero_windows,speed_pool_terms,speed_weighting\n",
    );
    for &b in &used_bins {
        let (lo, hi) = bin_edges(b);
        let raw_b = sizes[0][0][b].values;
        let raw_s = sizes[0][1][b].values;
        let _ = writeln!(
            s,
            "{b},{lo},{hi},{},{},{raw_b},{raw_s},{},{},{},{},{:.6},{},{}",
            sbb[b].terms,
            sizes[0][0][b].nonzeros,
            bin_query_terms[b],
            bin_occ[b],
            nz_windows_per_bin[b],
            windows_per_bin[b],
            nz_windows_per_bin[b] as f64 / windows_per_bin[b].max(1) as f64,
            pool_info[b].0,
            pool_info[b].1
        );
    }
    f.write_all(s.as_bytes()).map_err(|e| e.to_string())?;

    // sbbound
    let mut f = create_new(&outputs[1])?;
    let hybrid_idx = o
        .codecs
        .iter()
        .position(|&e| e == LabEntry::ParkerHybridRepro);
    let mut s = String::from(
        "bin,lo,hi,terms,blocks,nonzero_blocks,zero_blocks,zero_blocks_in_nonzero_sb,frac_zero_blocks_gaining_bound,mean_ratio_sb_over_b,ratio_of_sums,sb_mismatch,hybrid_block_bytes,cum_terms,cum_hybrid_block_bytes,cum_frac_zero_gaining,cum_mean_ratio\n",
    );
    let mut cum = SbBound::default();
    let mut cum_bytes = 0u64;
    for &b in &used_bins {
        let e = sbb[b];
        let (lo, hi) = bin_edges(b);
        let hb = hybrid_idx.map_or(0, |i| sizes[i][0][b].parts.total() as u64);
        cum.terms += e.terms;
        cum.zero_blocks += e.zero_blocks;
        cum.zero_blocks_in_nonzero_sb += e.zero_blocks_in_nonzero_sb;
        cum.nonzero_blocks += e.nonzero_blocks;
        cum.ratio_sum += e.ratio_sum;
        cum_bytes += hb;
        let _ = writeln!(
            s,
            "{b},{lo},{hi},{},{},{},{},{},{:.6},{:.4},{:.4},{},{},{},{},{:.6},{:.4}",
            e.terms,
            e.blocks,
            e.nonzero_blocks,
            e.zero_blocks,
            e.zero_blocks_in_nonzero_sb,
            e.zero_blocks_in_nonzero_sb as f64 / e.zero_blocks.max(1) as f64,
            e.ratio_sum / e.nonzero_blocks.max(1) as f64,
            e.sb_sum_over_nonzero as f64 / e.b_sum.max(1) as f64,
            e.sb_mismatch,
            hb,
            cum.terms,
            cum_bytes,
            cum.zero_blocks_in_nonzero_sb as f64 / cum.zero_blocks.max(1) as f64,
            cum.ratio_sum / cum.nonzero_blocks.max(1) as f64,
        );
    }
    f.write_all(s.as_bytes()).map_err(|e| e.to_string())?;

    // main CSV
    let mut f = create_new(&outputs[2])?;
    let mut s = String::from(
        "level,codec,bin,lo,hi,terms,values,nonzeros,bytes,meta_bytes,dense_bytes,sparse_bytes,bits_per_nonzero,pct_of_raw,query_occurrences,ns_window,ns_window_nz,ns_value_full\n",
    );
    // Per codec, per level: (bytes, ns/window, ns/window nz, ns/value full).
    type LevelTotals = (u64, Option<f64>, Option<f64>, Option<f64>);
    let mut totals: Vec<[LevelTotals; 2]> = Vec::new();
    for (ci, name) in names.iter().enumerate() {
        let mut tot_row = [(0u64, None, None, None); 2];
        for (li, level) in LEVELS.iter().enumerate() {
            let mut all = SizeAcc::default();
            let (mut wsum, mut w_any, mut w_nz, mut w_full) = (0.0, 0.0, 0.0, 0.0);
            for &b in &used_bins {
                let a = sizes[ci][li][b];
                all.terms += a.terms;
                all.values += a.values;
                all.nonzeros += a.nonzeros;
                all.parts.meta += a.parts.meta;
                all.parts.dense += a.parts.dense;
                all.parts.sparse += a.parts.sparse;
                let sp = speed[ci][b];
                let (nw, nwz, full) = match (sp, li) {
                    (Some(x), 0) => (
                        Some(x.ns_window),
                        Some(x.ns_window_nz),
                        Some(x.ns_value_full_blocks),
                    ),
                    (Some(x), _) => (None, None, Some(x.ns_value_full_sb)),
                    (None, _) => (None, None, None),
                };
                if let Some(fv) = full
                    && bin_occ[b] > 0.0
                {
                    wsum += bin_occ[b];
                    w_full += bin_occ[b] * fv;
                    w_any += bin_occ[b] * nw.unwrap_or(0.0);
                    w_nz += bin_occ[b] * nwz.unwrap_or(0.0);
                }
                let (lo, hi) = bin_edges(b);
                let bytes = a.parts.total() as u64;
                let _ = writeln!(
                    s,
                    "{level},{name},{b},{lo},{hi},{},{},{},{bytes},{},{},{},{:.3},{:.4},{},{},{},{}",
                    a.terms,
                    a.values,
                    a.nonzeros,
                    a.parts.meta,
                    a.parts.dense,
                    a.parts.sparse,
                    8.0 * bytes as f64 / a.nonzeros.max(1) as f64,
                    100.0 * bytes as f64 / a.values.max(1) as f64,
                    bin_occ[b],
                    fmt_opt(nw),
                    fmt_opt(nwz),
                    fmt_opt(full)
                );
            }
            let bytes = all.parts.total() as u64;
            let wavg = |x: f64| if wsum > 0.0 { Some(x / wsum) } else { None };
            let (aw, awz) = if li == 0 {
                (wavg(w_any), wavg(w_nz))
            } else {
                (None, None)
            };
            let af = wavg(w_full);
            tot_row[li] = (bytes, aw, awz, af);
            let _ = writeln!(
                s,
                "{level},{name},ALL,,,{},{},{},{bytes},{},{},{},{:.3},{:.4},{},{},{},{}",
                all.terms,
                all.values,
                all.nonzeros,
                all.parts.meta,
                all.parts.dense,
                all.parts.sparse,
                8.0 * bytes as f64 / all.nonzeros.max(1) as f64,
                100.0 * bytes as f64 / all.values.max(1) as f64,
                bin_occ.iter().sum::<f64>(),
                fmt_opt(aw),
                fmt_opt(awz),
                fmt_opt(af)
            );
        }
        totals.push(tot_row);
    }
    f.write_all(s.as_bytes()).map_err(|e| e.to_string())?;

    // markdown summary
    let mut m = String::new();
    let _ = writeln!(m, "# codec_lab: {}\n", o.out.display());
    let _ = writeln!(
        m,
        "- blocks `{}`, superblocks `{}`, queries `{}` ({} queries, {} term uses)",
        o.blocks.display(),
        o.superblocks.display(),
        o.queries.display(),
        q.n_queries,
        q.n_pairs
    );
    let _ = writeln!(
        m,
        "- terms scanned {n_terms}; codecs {names:?}; pool {} terms/bin; {} samples; reps {} (median, after 1 warm-up); seed {}; window checks/row {}",
        o.pool, o.samples, o.reps, o.seed, o.check_windows
    );
    let _ = writeln!(
        m,
        "- scan {scan_secs:.1} s (all round trips checked), speed {speed_secs:.1} s, total {:.1} s",
        started.elapsed().as_secs_f64()
    );
    let mism: u64 = sbb.iter().map(|e| e.sb_mismatch).sum();
    let _ = writeln!(
        m,
        "- superblock max == max of its 16 block maxes: {} mismatches\n",
        mism
    );
    let _ = writeln!(
        m,
        "ns columns: query-weighted over bins (weight = query term uses in the bin). `ns/window` = random window; `nz` = nonzero windows only.\n"
    );
    let _ = writeln!(
        m,
        "| codec | blocks B | superblocks B | total B | ns/window | ns/window nz | ns/value blocks | ns/value sb |"
    );
    let _ = writeln!(m, "|---|---:|---:|---:|---:|---:|---:|---:|");
    for (ci, name) in names.iter().enumerate() {
        let [b, sbt] = totals[ci];
        let _ = writeln!(
            m,
            "| {name} | {} | {} | {} | {} | {} | {} | {} |",
            b.0,
            sbt.0,
            b.0 + sbt.0,
            fmt_opt(b.1),
            fmt_opt(b.2),
            fmt_opt(b.3),
            fmt_opt(sbt.3)
        );
    }
    let mut f = create_new(&outputs[3])?;
    f.write_all(m.as_bytes()).map_err(|e| e.to_string())?;

    // Per-term sizes (H4): one line per term × codec.
    let mut s =
        String::from("term,bin,nonzeros,query_occurrences,codec,blocks_bytes,superblocks_bytes\n");
    for (t, (nz, per)) in term_bytes.iter().enumerate() {
        for (ci, name) in names.iter().enumerate() {
            let _ = writeln!(
                s,
                "{t},{},{nz},{},{name},{},{}",
                term_bin[t],
                occ(t),
                per[ci][0],
                per[ci][1]
            );
        }
    }
    let mut f = create_new(&outputs[4])?;
    f.write_all(s.as_bytes()).map_err(|e| e.to_string())?;

    // I3: every speed run (blocks: window + full-row ns; superblocks: full-row ns/value).
    let mut s = String::from(
        "codec,bin,run,ns_window,ns_window_nz,ns_value_full_blocks,ns_value_full_sb\n",
    );
    for (ci, name) in names.iter().enumerate() {
        for (b, runs) in speed_runs[ci].iter().enumerate() {
            for (k, x) in runs.iter().enumerate() {
                let _ = writeln!(
                    s,
                    "{name},{b},{k},{:.3},{:.3},{:.4},{:.4}",
                    x.ns_window, x.ns_window_nz, x.ns_value_full_blocks, x.ns_value_full_sb
                );
            }
        }
    }
    let mut f = create_new(&outputs[5])?;
    f.write_all(s.as_bytes()).map_err(|e| e.to_string())?;
    print!("{m}");
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("see the doc comment at the top of examples/codec_lab.rs");
        return ExitCode::SUCCESS;
    }
    match parse_args(&args).and_then(run) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("codec_lab: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn parses_and_rejects() {
        let base = "--blocks a --superblocks b --queries q --out o";
        let o = parse_args(&args(base)).unwrap();
        assert_eq!(o.codecs, LabEntry::f2());
        assert!(o.speed);
        let o = parse_args(&args(&format!("{base} --codecs all --no-speed"))).unwrap();
        assert_eq!(o.codecs, LabEntry::all());
        assert!(!o.speed);
        let o = parse_args(&args(&format!("{base} --codecs Raw,parkerhybridrepro"))).unwrap();
        assert_eq!(o.codecs, vec![LabEntry::Raw, LabEntry::ParkerHybridRepro]);
        assert!(parse_args(&args(&format!("{base} --codecs Nope"))).is_err());
        assert!(parse_args(&args(&format!("{base} --reps 0"))).is_err());
        assert!(parse_args(&args(&format!("{base} --bogus 1"))).is_err());
        assert!(parse_args(&args("--blocks a")).is_err());
    }
}
