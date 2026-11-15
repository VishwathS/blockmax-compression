//! `trace_replay` (iteration K): replays the block-level reads that search really made
//! (hp-lab `search --trace-reads`) against lab codecs, with per-term caching like a real
//! search cursor (see `src/lab/replay.rs`).
//!
//! ```text
//! trace_replay --trace <file.trace> --blocks <prefix>._blocks.bin --out ~/lsp-work/results/<name>
//!              [--codecs k|all|Name,Name,...] [--reps 3] [--max-queries N] [--access-only]
//! ```
//!
//! 1. Reads the trace, writes access-pattern statistics (`<out>_access.md`).
//! 2. Copies the block rows of every traced term out of the (memmapped) grid, bins each
//!    term by list length (nonzero block maxes, the lab's power-of-two bins).
//! 3. Per codec: encodes those rows, then for each policy (window / group / adaptive),
//!    without and (if the codec has one) with prefetch: one warm-up pass, then `--reps`
//!    timed passes over all traced queries (median pass reported), then one pass per bin
//!    with only that bin's terms. Every pass's checksum must equal the reference computed
//!    from the plain values, else the program stops (a decode bug).
//!
//! Outputs (refuses to overwrite): `<out>.csv` (codec × policy × prefetch), `<out>_bins.csv`
//! (… × bin), `<out>_access.md`, `<out>.md` (ranking). Rows are written as they finish.
//!
//! Codec set `k` (default): SimdBp256, SimdBp256+Window, ParkerHybridRepro, the T sweep
//! (T = 16 / 32 / 64), Hybrid+Mask+Window+Meta, Idx8, PEF, OptPFD, Simple8b, and Raw (reference).
//!
//! Run it pinned and niced: `nice -n 10 taskset -c 2 target/release/examples/trace_replay ...`

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::fs::File;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use codecs::grid::Grid;
use codecs::lab::replay::{self, AccessStats, Policy, Prepared, Record};
use codecs::lab::{CodecVisitor, LabCodec, LabEntry, bin_of};

struct Opts {
    trace: PathBuf,
    blocks: PathBuf,
    out: PathBuf,
    codecs: Vec<LabEntry>,
    reps: usize,
    max_queries: Option<usize>,
    access_only: bool,
}

fn k_set() -> Vec<LabEntry> {
    vec![
        LabEntry::SimdBp256,
        LabEntry::SimdBp256Window,
        LabEntry::ParkerHybridRepro,
        LabEntry::HybridT(16),
        LabEntry::HybridT(32),
        LabEntry::HybridT(64),
        LabEntry::HybridMaskWindowMeta,
        LabEntry::HybridIdx(8),
        LabEntry::PartitionedEf,
        LabEntry::OptPfd,
        LabEntry::Simple8b,
        LabEntry::Raw,
    ]
}

fn parse_args(args: &[String]) -> Result<Opts, String> {
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    let mut access_only = false;
    let mut it = args.iter();
    while let Some(key) = it.next() {
        if key == "--access-only" {
            access_only = true;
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
    let trace = path(take("trace"), "trace")?;
    let blocks = path(take("blocks"), "blocks")?;
    let out = path(take("out"), "out")?;
    let reps: usize =
        take("reps").map_or(Ok(3), |s| s.parse().map_err(|_| format!("--reps: {s}")))?;
    let max_queries = take("max-queries")
        .map(|s| s.parse().map_err(|_| format!("--max-queries: {s}")))
        .transpose()?;
    let codecs = match take("codecs").as_deref() {
        None | Some("k") => k_set(),
        Some("all") => LabEntry::all(),
        Some(list) => list
            .split(',')
            .map(|n| LabEntry::from_name(n.trim()).ok_or(format!("unknown codec {n:?}")))
            .collect::<Result<_, _>>()?,
    };
    if let Some(k) = map.keys().next() {
        return Err(format!("unknown option --{k}"));
    }
    if reps == 0 {
        return Err("--reps must be at least 1".into());
    }
    Ok(Opts {
        trace,
        blocks,
        out,
        codecs,
        reps,
        max_queries,
        access_only,
    })
}

fn with_suffix(out: &Path, suffix: &str) -> PathBuf {
    PathBuf::from(format!("{}{suffix}", out.display()))
}

fn create_new(path: &Path) -> Result<File, String> {
    File::create_new(path).map_err(|e| format!("can't create {} (exists?): {e}", path.display()))
}

fn pct(v: &mut [u64], p: f64) -> u64 {
    if v.is_empty() {
        return 0;
    }
    v.sort_unstable();
    let i = ((v.len() as f64 - 1.0) * p).round() as usize;
    v[i]
}

/// Access-pattern report (K1).
fn access_report(recs: &[Record], trace: &Path) -> String {
    let s = AccessStats::of(recs);
    let mut w: Vec<u64> = s.windows_per_query.iter().map(|&x| u64::from(x)).collect();
    let mut t: Vec<u64> = s.terms_per_query.iter().map(|&x| u64::from(x)).collect();
    let mut m = String::new();
    let f = |a: u64, b: u64| if b == 0 { 0.0 } else { a as f64 / b as f64 };
    let _ = writeln!(m, "# Access pattern of `{}`\n", trace.display());
    let _ = writeln!(
        m,
        "queries {}, (query, term) read sequences {}, reads {}",
        s.queries, s.term_seqs, s.reads
    );
    let _ = writeln!(
        m,
        "\n| | mean | p10 | p50 | p90 | p99 | max |\n|---|---:|---:|---:|---:|---:|---:|"
    );
    let mean_w = f(w.iter().sum(), w.len() as u64);
    let mean_t = f(t.iter().sum(), t.len() as u64);
    let _ = writeln!(
        m,
        "| windows per query term (= filter length) | {:.1} | {} | {} | {} | {} | {} |",
        mean_w,
        pct(&mut w, 0.1),
        pct(&mut w, 0.5),
        pct(&mut w, 0.9),
        pct(&mut w, 0.99),
        pct(&mut w, 1.0)
    );
    let _ = writeln!(
        m,
        "| terms per query | {:.1} | {} | {} | {} | {} | {} |",
        mean_t,
        pct(&mut t, 0.1),
        pct(&mut t, 0.5),
        pct(&mut t, 0.9),
        pct(&mut t, 0.99),
        pct(&mut t, 1.0)
    );
    let _ = writeln!(
        m,
        "\n- reads in the same 256-group as that term's previous read: **{:.1}%**",
        100.0 * f(s.same_group, s.reads)
    );
    let _ = writeln!(
        m,
        "- reads of the window right after the previous one (stride 1): {:.1}%",
        100.0 * f(s.adjacent, s.reads)
    );
    let _ = writeln!(
        m,
        "- windows read per group touch (mean run length): **{:.2}** (groups touched {}, reads {})",
        f(s.reads, s.groups_touched),
        s.groups_touched,
        s.reads
    );
    let _ = writeln!(
        m,
        "\nRun length (windows read from one group before moving on), share of group touches:\n"
    );
    let _ = writeln!(m, "| run | share | cumulative |\n|---:|---:|---:|");
    let mut cum = 0u64;
    for k in 1..17 {
        cum += s.run_len[k];
        let _ = writeln!(
            m,
            "| {k} | {:.1}% | {:.1}% |",
            100.0 * f(s.run_len[k], s.groups_touched),
            100.0 * f(cum, s.groups_touched)
        );
    }
    let strides: u64 = s.stride_log2.iter().sum();
    let _ = writeln!(
        m,
        "\nStride (window id difference to the previous read of the same term), share of strides:\n"
    );
    let _ = writeln!(m, "| stride | share | cumulative |\n|---|---:|---:|");
    let mut cum = 0u64;
    for k in 0..33 {
        if s.stride_log2[k] == 0 {
            continue;
        }
        cum += s.stride_log2[k];
        let (lo, hi) = (1u64 << k, (1u64 << (k + 1)) - 1);
        let label = if lo == hi {
            format!("{lo}")
        } else {
            format!("{lo}–{hi}")
        };
        let _ = writeln!(
            m,
            "| {label} | {:.2}% | {:.2}% |",
            100.0 * f(s.stride_log2[k], strides),
            100.0 * f(cum, strides)
        );
    }
    let _ = writeln!(
        m,
        "\nRandom lab bench (F–I) for comparison: windows drawn uniformly from 1,105,228 / 16 = 69,077 \
         windows (4,318 groups), so P(same group as the previous read of the term) ≈ 1/4,318 = 0.02% \
         and a decode never reuses anything."
    );
    m
}

/// Per-term data shared by all codecs.
struct Terms {
    /// Term ids in row order.
    ids: Vec<u16>,
    /// Block rows (u8), copied out of the grid.
    rows: Vec<Vec<u8>>,
    bin: Vec<usize>,
}

struct Bench<'a> {
    terms: &'a Terms,
    full: &'a [Prepared],
    full_ref: u64,
    per_bin: &'a [(usize, usize, Vec<Prepared>, u64)], // (bin, n_terms, queries, reference)
    reps: usize,
    csv: &'a mut File,
    bins_csv: &'a mut File,
    summary: &'a mut Vec<(String, String, bool, f64, f64, u64)>, // codec, policy, pf, ns/read, ns/query, bytes
    err: Option<String>,
}

fn median_f(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    let m = v.len() / 2;
    if v.len() % 2 == 1 {
        v[m]
    } else {
        (v[m - 1] + v[m]) / 2.0
    }
}

impl CodecVisitor for Bench<'_> {
    fn visit<C: LabCodec>(&mut self, codec: &C) {
        if self.err.is_some() {
            return;
        }
        let name = codec.name();
        let t = Instant::now();
        let rows: Vec<C::Row> = self.terms.rows.iter().map(|v| codec.encode(v)).collect();
        let encode_s = t.elapsed().as_secs_f64();
        let bytes: u64 = rows.iter().map(|r| codec.stored_bytes(r) as u64).sum();
        let reads: u64 = self.full.iter().map(|q| q.reads()).sum();
        eprintln!(
            "[{name}] encoded {} rows in {encode_s:.1} s, {bytes} stored bytes",
            rows.len()
        );
        let pfs: &[bool] = if C::HAS_PREFETCH {
            &[false, true]
        } else {
            &[false]
        };
        for policy in Policy::ALL {
            for &pf in pfs {
                // warm-up + checksum
                let t0 = Instant::now();
                let (sum, _) = replay::replay(codec, &rows, self.full, policy, pf);
                let warm_s = t0.elapsed().as_secs_f64();
                if sum != self.full_ref {
                    self.err = Some(format!(
                        "{name} {} pf={pf}: checksum {sum} != reference {}",
                        policy.name(),
                        self.full_ref
                    ));
                    return;
                }
                // Long passes: fewer reps (keeps the whole run within hours).
                let reps = if warm_s > 20.0 { 1 } else { self.reps };
                // (total ns, per-query ns) of every timed pass; the median pass is reported
                let mut passes: Vec<(u64, Vec<u64>)> = Vec::new();
                for _ in 0..reps {
                    let (s, ns) = replay::replay(codec, &rows, self.full, policy, pf);
                    assert_eq!(s, self.full_ref);
                    passes.push((ns.iter().sum(), ns));
                }
                let pass_ns: Vec<f64> = passes.iter().map(|p| p.0 as f64).collect();
                passes.sort_by_key(|p| p.0);
                let per_query = passes[passes.len() / 2].1.clone();
                let med = median_f(pass_ns.clone());
                let ns_read = med / reads.max(1) as f64;
                let ns_query = med / self.full.len().max(1) as f64;
                let mut pq = per_query.clone();
                let p50 = pct(&mut pq, 0.5);
                let p99 = pct(&mut pq, 0.99);
                let spread = pass_ns.iter().cloned().fold(f64::MIN, f64::max)
                    / pass_ns.iter().cloned().fold(f64::MAX, f64::min);
                let _ = writeln!(
                    self.csv,
                    "{name},{},{},{},{reads},{ns_read:.3},{ns_query:.1},{p50},{p99},{reps},{spread:.4},{bytes},{encode_s:.2},ok",
                    policy.name(),
                    pf as u8,
                    self.full.len()
                );
                let _ = self.csv.flush();
                eprintln!(
                    "[{name}] {:>8} pf={} {ns_read:8.2} ns/read {ns_query:12.1} ns/query (reps {reps}, spread {spread:.3})",
                    policy.name(),
                    pf as u8
                );
                self.summary.push((
                    name.clone(),
                    policy.name().into(),
                    pf,
                    ns_read,
                    ns_query,
                    bytes,
                ));
                // per bin: one warm-up, then the median of up to 3 passes
                for (b, nt, qs, refsum) in self.per_bin {
                    let r: u64 = qs.iter().map(|q| q.reads()).sum();
                    let (s, _) = replay::replay(codec, &rows, qs, policy, pf);
                    if s != *refsum {
                        self.err = Some(format!(
                            "{name} {} pf={pf} bin {b}: checksum mismatch",
                            policy.name()
                        ));
                        return;
                    }
                    let mut v = Vec::new();
                    for _ in 0..reps.min(3) {
                        let (_, ns) = replay::replay(codec, &rows, qs, policy, pf);
                        v.push(ns.iter().sum::<u64>() as f64);
                    }
                    let _ = writeln!(
                        self.bins_csv,
                        "{name},{},{},{b},{nt},{r},{:.3}",
                        policy.name(),
                        pf as u8,
                        median_f(v) / r.max(1) as f64
                    );
                }
                let _ = self.bins_csv.flush();
            }
        }
    }
}

fn run(o: Opts) -> Result<(), String> {
    let started = Instant::now();
    let bytes = std::fs::read(&o.trace).map_err(|e| format!("{}: {e}", o.trace.display()))?;
    let (max_q, mut recs) = replay::parse(&bytes)?;
    if let Some(n) = o.max_queries {
        recs.truncate(n);
    }
    eprintln!(
        "trace {}: {} records (header N = {max_q})",
        o.trace.display(),
        recs.len()
    );
    let access_path = with_suffix(&o.out, "_access.md");
    let report = access_report(&recs, &o.trace);
    create_new(&access_path)?
        .write_all(report.as_bytes())
        .map_err(|e| e.to_string())?;
    eprintln!("wrote {}", access_path.display());
    if o.access_only {
        return Ok(());
    }

    // Distinct terms -> rows
    let grid = Grid::open(&o.blocks).map_err(|e| e.to_string())?;
    let mut ids: Vec<u16> = recs.iter().flat_map(|r| r.terms.iter().copied()).collect();
    ids.sort_unstable();
    ids.dedup();
    eprintln!(
        "{} distinct terms; copying their block rows ({:.2} GB)",
        ids.len(),
        ids.len() as f64 * grid.n_blocks() as f64 / 1e9
    );
    let mut rows = Vec::with_capacity(ids.len());
    let mut bin = Vec::with_capacity(ids.len());
    for &t in &ids {
        let t = usize::from(t);
        if t >= grid.n_terms() {
            return Err(format!(
                "term {t} not in the grid ({} terms)",
                grid.n_terms()
            ));
        }
        let r = grid.row(t).to_vec();
        grid.release_row(t);
        bin.push(bin_of(r.iter().filter(|&&b| b != 0).count() as u64));
        rows.push(r);
    }
    let terms = Terms { ids, rows, bin };
    let index: HashMap<u16, usize> = terms.ids.iter().enumerate().map(|(i, &t)| (t, i)).collect();
    let vals: Vec<&[u8]> = terms.rows.iter().map(|r| &r[..]).collect();
    let full = replay::prepare(&recs, |t| index.get(&t).copied());
    let full_ref = replay::reference_checksum(&vals, &full);
    let mut bins: Vec<usize> = terms.bin.clone();
    bins.sort_unstable();
    bins.dedup();
    let per_bin: Vec<(usize, usize, Vec<Prepared>, u64)> = bins
        .iter()
        .map(|&b| {
            let qs = replay::prepare(&recs, |t| {
                index.get(&t).copied().filter(|&i| terms.bin[i] == b)
            });
            let r = replay::reference_checksum(&vals, &qs);
            let nt = terms.bin.iter().filter(|&&x| x == b).count();
            (b, nt, qs, r)
        })
        .collect();

    let csv_path = with_suffix(&o.out, ".csv");
    let bins_path = with_suffix(&o.out, "_bins.csv");
    let md_path = with_suffix(&o.out, ".md");
    if md_path.exists() {
        return Err(format!("{} exists", md_path.display()));
    }
    let mut csv = create_new(&csv_path)?;
    let mut bins_csv = create_new(&bins_path)?;
    let _ = writeln!(
        csv,
        "codec,policy,prefetch,queries,reads,ns_read,ns_query_mean,ns_query_p50,ns_query_p99,reps,pass_spread,stored_bytes_traced_terms,encode_s,checksum"
    );
    let _ = writeln!(bins_csv, "codec,policy,prefetch,bin,terms,reads,ns_read");
    let mut summary = Vec::new();
    let mut bench = Bench {
        terms: &terms,
        full: &full,
        full_ref,
        per_bin: &per_bin,
        reps: o.reps,
        csv: &mut csv,
        bins_csv: &mut bins_csv,
        summary: &mut summary,
        err: None,
    };
    for e in &o.codecs {
        e.accept(&mut bench);
        if let Some(err) = bench.err.take() {
            return Err(format!("STOP: {err}"));
        }
    }

    // Ranking: best policy per codec by ns/query.
    let mut best: BTreeMap<String, (String, bool, f64, f64, u64)> = BTreeMap::new();
    for (c, p, pf, nr, nq, b) in &summary {
        let e = best
            .entry(c.clone())
            .or_insert((p.clone(), *pf, *nr, *nq, *b));
        if *nq < e.3 {
            *e = (p.clone(), *pf, *nr, *nq, *b);
        }
    }
    let mut ranked: Vec<_> = best.into_iter().collect();
    ranked.sort_by(|a, b| a.1.3.total_cmp(&b.1.3));
    let mut md = String::new();
    let _ = writeln!(
        md,
        "# Trace replay `{}`\n\n{} queries, {} reads, {} distinct terms; reps {} (median pass). \
         Elapsed {:.0} s.\n",
        o.trace.display(),
        full.len(),
        full.iter().map(|q| q.reads()).sum::<u64>(),
        terms.ids.len(),
        o.reps,
        started.elapsed().as_secs_f64()
    );
    let _ = writeln!(
        md,
        "Best policy per codec (ns per read / per query; bytes = stored bytes of the traced terms' block rows):\n"
    );
    let _ = writeln!(
        md,
        "| codec | best policy | prefetch | ns/read | µs/query | MB (traced terms) |\n|---|---|---|---:|---:|---:|"
    );
    for (c, (p, pf, nr, nq, b)) in &ranked {
        let _ = writeln!(
            md,
            "| {c} | {p} | {} | {nr:.2} | {:.1} | {:.1} |",
            if *pf { "yes" } else { "no" },
            nq / 1000.0,
            *b as f64 / 1e6
        );
    }
    let _ = writeln!(
        md,
        "\nAll policies:\n\n| codec | policy | prefetch | ns/read | µs/query |\n|---|---|---|---:|---:|"
    );
    for (c, p, pf, nr, nq, _) in &summary {
        let _ = writeln!(
            md,
            "| {c} | {p} | {} | {nr:.2} | {:.1} |",
            if *pf { "yes" } else { "no" },
            nq / 1000.0
        );
    }
    create_new(&md_path)?
        .write_all(md.as_bytes())
        .map_err(|e| e.to_string())?;
    eprintln!(
        "wrote {}, {}, {}, {} in {:.0} s",
        csv_path.display(),
        bins_path.display(),
        md_path.display(),
        access_path.display(),
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "{}",
            include_str!("trace_replay.rs")
                .lines()
                .take(25)
                .collect::<Vec<_>>()
                .join("\n")
        );
        return ExitCode::SUCCESS;
    }
    match parse_args(&args).and_then(run) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("trace_replay: {e}");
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
        let o = parse_args(&args("--trace t --blocks b --out o")).unwrap();
        assert_eq!(o.codecs, k_set());
        assert_eq!(o.reps, 3);
        let o = parse_args(&args(
            "--trace t --blocks b --out o --codecs all --reps 1 --access-only",
        ))
        .unwrap();
        assert!(o.access_only && o.codecs.len() == LabEntry::all().len());
        assert!(parse_args(&args("--trace t --blocks b")).is_err());
        assert!(parse_args(&args("--trace t --blocks b --out o --bogus 1")).is_err());
        assert!(parse_args(&args("--trace t --blocks b --out o --codecs Nope")).is_err());
        // every k-set name resolves
        for e in k_set() {
            assert_eq!(LabEntry::from_name(&e.name()), Some(e));
        }
    }
}
