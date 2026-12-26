//! FROZEN (listed in ~/lsp-work/orch/FROZEN_BENCH.sha256; never edit it in an experiment).
//! Access simulator for block size one (see `src/access/` and `research/simulator_plan.md`).
//!
//! bs1_access validate --ciff P --queries P --grid P._superblocks.bin --trace P
//!     Compares the superblock selection at 128-document superblocks with a trace of real search.
//! bs1_access run --ciff P --queries P --out DIR
//!     Writes DIR/access_<geometry>_<config>.tsv for 32/1, 64/1 and 128/1 and configs A and C.
//! nice -n 10 taskset -c 2 bs1_access time --ciff P --queries P --out DIR [--every N] [--layouts a,b]
//!     Times the same reads on the pinned core and writes DIR/timing_<geometry>_<config>.tsv.
//!     Build it with target-cpu=native, as Parker's search is built.
//! nice -n 10 taskset -c 2 bs1_access night --format NAME --ciff P --queries P --dataset LABEL
//!         --task ID --branch B --commit C --timing research/timing.tsv
//!     The night job's second step: times one format at 64/1, configs A and C, compares its
//!     answers with the frozen hashes (`src/access/answers.rs`) and appends one row per
//!     config. On a missing reader or a wrong answer it writes no row and fails.
use codecs::access::probe::Cost;
use codecs::access::readers::{self, ALL};
use codecs::access::select::{self, CONFIG_A, CONFIG_C, Config, QueryTerm};
use codecs::access::timed::{self, Stored, Tally, Timed, Visitor};
use codecs::access::{Geometry, MaximaRead, Occupied, QueryCost, Term, answers, ciff};
use codecs::bs1::{Posting, superblock_maxima};
use codecs::grid::Grid;
use codecs::lab::replay;
use std::collections::HashMap;
use std::error::Error;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufRead, BufReader, Write as _};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::Instant;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
/// User decision 2026-12-25 (CLAUDE.md).
const DISK_FLOOR: u64 = 60_000_000_000;
const THREADS: usize = 6;

fn check_disk() -> Result<()> {
    let out = Command::new("df")
        .env("LC_ALL", "C")
        .args(["-B1", "--output=avail", "/home/vishwath/lsp-work"])
        .output()?;
    let free: u64 = std::str::from_utf8(&out.stdout)?
        .split_whitespace()
        .last()
        .ok_or("empty df output")?
        .parse()?;
    if free < DISK_FLOOR {
        return Err(format!("only {free} bytes free, floor is {DISK_FLOOR}").into());
    }
    Ok(())
}

/// Reads the CIFF once. Calls `work(term id, postings)` on worker threads for every term that
/// `wanted` accepts. Returns the term names if `names` is set.
fn stream(
    path: &str,
    names: bool,
    wanted: impl Fn(u32) -> bool,
    work: impl Fn(u32, u32, Vec<Posting>) + Sync,
) -> Result<(u32, Vec<String>)> {
    let mut input = BufReader::with_capacity(1 << 20, File::open(path)?);
    let (terms, docs) = ciff::header(&ciff::message(&mut input, 1 << 20)?)?;
    let mut list = Vec::new();
    let (tx, rx) = mpsc::sync_channel::<(u32, Vec<u8>)>(2 * THREADS);
    let rx = Mutex::new(rx);
    std::thread::scope(|s| -> Result<()> {
        let tx = tx; // dropped at the end of this closure, which ends the workers
        for _ in 0..THREADS {
            s.spawn(|| {
                move_worker();
                loop {
                    let next = rx.lock().unwrap().recv();
                    let Ok((id, bytes)) = next else { break };
                    work(
                        id,
                        docs,
                        ciff::postings(&bytes, docs).expect("bad CIFF term"),
                    );
                }
            });
        }
        for id in 0..terms as u32 {
            let bytes = ciff::message(&mut input, 32 * docs as usize)?;
            if names {
                list.push(ciff::term_name(&bytes)?.to_string());
            }
            if wanted(id) {
                tx.send((id, bytes))?;
            }
        }
        Ok(())
    })?;
    Ok((docs, list))
}

/// Runs `f(i)` for i in 0..n on the worker threads and returns the results in order.
fn parallel<T: Send + Default>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let slots: Vec<Mutex<T>> = (0..n).map(|_| Mutex::default()).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..THREADS {
            s.spawn(|| {
                move_worker();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= n {
                        break;
                    }
                    *slots[i].lock().unwrap() = f(i);
                }
            });
        }
    });
    slots.into_iter().map(|m| m.into_inner().unwrap()).collect()
}

/// The queries, each reduced to the terms beta keeps.
struct Queries {
    kept: Vec<Vec<QueryTerm>>,
    /// Distinct kept terms, sorted.
    terms: Vec<u32>,
}

impl Queries {
    fn load(path: &str, names: &[String], beta: f32) -> Result<Self> {
        let ids: HashMap<String, u32> = names.iter().cloned().zip(0..).collect();
        if ids.len() != names.len() {
            return Err("duplicate term names in the CIFF".into());
        }
        let mut kept = Vec::new();
        for line in BufReader::new(File::open(path)?).lines() {
            let (_, q) = select::parse_query(&line?, &ids).ok_or("bad query line")?;
            kept.push(select::kept_terms(&q, beta));
        }
        let mut terms: Vec<u32> = kept.iter().flatten().map(|t| t.0).collect();
        terms.sort_unstable();
        terms.dedup();
        Ok(Self { kept, terms })
    }
    /// Every `n`-th query only.
    fn every(self, n: usize) -> Self {
        let kept: Vec<_> = self.kept.into_iter().step_by(n).collect();
        let mut terms: Vec<u32> = kept.iter().flatten().map(|t| t.0).collect();
        terms.sort_unstable();
        terms.dedup();
        Self { kept, terms }
    }
    fn slot(&self, term: u32) -> Option<usize> {
        self.terms.binary_search(&term).ok()
    }
}

/// Per kept term: k-th largest impacts and one dense row of superblock maxima per size.
#[derive(Default)]
struct TermMaxima {
    kth10: u8,
    kth1000: u8,
    rows: Vec<Vec<u8>>,
}

impl TermMaxima {
    fn new(docs: u32, sbs: &[u32], postings: &[Posting]) -> Self {
        let mut v: Vec<u8> = postings.iter().map(|p| p.1).collect();
        v.sort_unstable_by(|a, b| b.cmp(a));
        let rows = sbs.iter().map(|&sb| {
            let mut row = vec![0; docs.div_ceil(sb) as usize];
            for (j, m) in superblock_maxima(postings, sb) {
                row[j as usize] = m;
            }
            row
        });
        Self {
            kth10: v.get(9).copied().unwrap_or(0),
            kth1000: v.get(999).copied().unwrap_or(0),
            rows: rows.collect(),
        }
    }
    fn kth(&self, k: usize) -> u8 {
        match k {
            10 => self.kth10,
            1000 => self.kth1000,
            _ => panic!("only k = 10 and k = 1000 are collected"),
        }
    }
}

fn collect_maxima(path: &str, q: &Queries, sbs: &[u32]) -> Result<Vec<TermMaxima>> {
    let slots: Vec<Mutex<TermMaxima>> = q.terms.iter().map(|_| Mutex::default()).collect();
    stream(
        path,
        false,
        |id| q.slot(id).is_some(),
        |id, docs, postings| {
            *slots[q.slot(id).unwrap()].lock().unwrap() = TermMaxima::new(docs, sbs, &postings);
        },
    )?;
    Ok(slots.into_iter().map(|m| m.into_inner().unwrap()).collect())
}

/// The superblocks every query selects; `row(slot)` is a kept term's row of maxima.
fn select_all<'a>(
    q: &Queries,
    maxima: &'a [TermMaxima],
    row: impl Fn(usize) -> &'a [u8] + Sync,
    c: Config,
) -> Vec<Vec<u32>> {
    parallel(q.kept.len(), |i| {
        let kept = &q.kept[i];
        let slots: Vec<usize> = kept.iter().map(|t| q.slot(t.0).unwrap()).collect();
        let weights = select::bound_weights(kept);
        let kth: Vec<u8> = slots.iter().map(|&s| maxima[s].kth(c.k)).collect();
        let rows: Vec<&[u8]> = slots.iter().map(|&s| row(s)).collect();
        let mut ubs = Vec::new();
        select::bounds(&rows, &weights, &mut ubs);
        select::select(&ubs, select::start_threshold(&kth, &weights), c.gamma, c.mu)
    })
}

/// Elements of `a` that are also in `b` (both sorted).
fn common(a: &[u32], b: &[u32]) -> usize {
    a.iter().filter(|x| b.binary_search(x).is_ok()).count()
}

fn validate(a: &Args) -> Result<bool> {
    let t0 = Instant::now();
    let (_, names) = stream(a.get("--ciff")?, true, |_| false, |_, _, _| {})?;
    let q = Queries::load(a.get("--queries")?, &names, CONFIG_A.beta)?;
    println!(
        "{} queries, {} distinct kept terms",
        q.kept.len(),
        q.terms.len()
    );
    let maxima = collect_maxima(a.get("--ciff")?, &q, &[128])?;
    let grid = Grid::open(Path::new(a.get("--grid")?))?;
    let differ = (0..q.terms.len())
        .filter(|&s| grid.row(q.terms[s] as usize) != &maxima[s].rows[0][..])
        .count();
    println!("superblock rows where the 128/8 grid and the CIFF differ: {differ}");
    let mine = select_all(&q, &maxima, |s| grid.row(q.terms[s] as usize), CONFIG_A);
    let (_, trace) = replay::parse(&std::fs::read(a.get("--trace")?)?)?;

    let (mut terms, mut terms_ok, mut order_ok) = (0, 0, 0);
    let (mut sbs, mut sbs_mine, mut sbs_ok, mut exact) = (0, 0, 0, 0);
    let (mut shown, mut with_flag) = (0, 0);
    for r in &trace {
        let i = r.query as usize;
        let theirs: Vec<u32> = r.terms.iter().map(|&t| u32::from(t)).collect();
        let kept: Vec<u32> = q.kept[i].iter().map(|t| t.0).collect();
        terms += theirs.len().max(kept.len());
        terms_ok += theirs.iter().filter(|t| kept.contains(t)).count();
        order_ok += usize::from(theirs == kept);
        // The trace stores the last, partial superblock as a flag, not in the list.
        let last = grid.n_blocks() as u32 - 1;
        with_flag += usize::from(if r.leftover {
            mine[i].split_last() == Some((&last, &r.windows[..]))
        } else {
            mine[i] == r.windows
        });
        sbs += r.windows.len();
        sbs_mine += mine[i].len();
        let ok = common(&r.windows, &mine[i]);
        sbs_ok += ok;
        let same = r.windows == mine[i];
        exact += usize::from(same);
        if !same && shown < 20 {
            shown += 1;
            let missing: Vec<_> = r
                .windows
                .iter()
                .filter(|w| !mine[i].contains(w))
                .take(5)
                .collect();
            let extra: Vec<_> = mine[i]
                .iter()
                .filter(|w| !r.windows.contains(w))
                .take(5)
                .collect();
            println!(
                "  query {i}: search {} mine {} common {ok}; terms same {}; only in search {missing:?}; only mine {extra:?}",
                r.windows.len(),
                mine[i].len(),
                theirs == kept
            );
        }
    }
    let term_rate = terms_ok as f64 / terms as f64;
    // Missing and extra superblocks both lower the rate.
    let sb_rate = sbs_ok as f64 / (sbs + sbs_mine - sbs_ok) as f64;
    println!(
        "kept terms: {terms_ok} of {terms} match ({:.4} %), {order_ok} of {} queries identical in order",
        100.0 * term_rate,
        trace.len()
    );
    println!(
        "superblocks: {sbs_ok} common, {sbs} in search, {sbs_mine} here: match {:.4} % (common / union)",
        100.0 * sb_rate
    );
    println!(
        "queries with exactly the same superblocks: {exact} of {}",
        trace.len()
    );
    println!(
        "queries identical once the trace's flag for the last partial superblock is counted: {with_flag} of {}",
        trace.len()
    );
    println!("({:.0} s)", t0.elapsed().as_secs_f64());
    Ok(term_rate >= 0.99 && sb_rate >= 0.99)
}

const SBS: [u32; 3] = [32, 64, 128];
const CONFIGS: [Config; 2] = [CONFIG_A, CONFIG_C];

/// Per query, summed over its kept terms: one layout at one geometry.
struct Totals {
    maxima: Vec<Cost>,
    /// By config.
    reads: Vec<Vec<QueryCost>>,
}

fn add(a: &mut QueryCost, b: &QueryCost) {
    a.cursor.add(&b.cursor);
    a.cold.add(&b.cold);
    a.with_empty.add(&b.with_empty);
    a.occupied += b.occupied;
    a.empty += b.empty;
    a.useful += b.useful;
}

/// `mean<TAB>median<TAB>p99` (nearest rank).
fn stats(mut v: Vec<u64>) -> String {
    v.sort_unstable();
    let rank = |q: f64| v[((q * v.len() as f64).ceil() as usize).max(1) - 1];
    let mean = v.iter().sum::<u64>() as f64 / v.len() as f64;
    format!("{mean:.1}\t{}\t{}", rank(0.5), rank(0.99))
}

fn cost_rows(out: &mut String, key: &str, costs: &[Cost]) {
    type Get = fn(&Cost) -> u64;
    let metrics: [(&str, Get); 6] = [
        ("bytes", |c| c.bytes),
        ("regions", |c| c.regions),
        ("values_decoded", |c| {
            c.items.positions + c.items.impacts + c.items.directory
        }),
        ("positions", |c| c.items.positions),
        ("impacts", |c| c.items.impacts),
        ("directory_items", |c| c.items.directory),
    ];
    for (name, get) in metrics {
        let _ = writeln!(
            out,
            "{key}\t{name}\t{}",
            stats(costs.iter().map(get).collect())
        );
    }
}

fn run(a: &Args) -> Result<()> {
    let t0 = Instant::now();
    let dir = Path::new(a.get("--out")?);
    let path = |sb: u32, c: &Config| dir.join(format!("access_{sb}-1_{}.tsv", c.name));
    for sb in SBS {
        for c in &CONFIGS {
            if path(sb, c).exists() {
                return Err(format!("{} exists, not overwriting", path(sb, c).display()).into());
            }
        }
    }
    let (docs, names) = stream(a.get("--ciff")?, true, |_| false, |_, _, _| {})?;
    let q = Queries::load(a.get("--queries")?, &names, CONFIG_A.beta)?;
    let n = q.kept.len();
    let maxima = collect_maxima(a.get("--ciff")?, &q, &SBS)?;
    // selected[geometry][config][query]
    let selected: Vec<Vec<Vec<Vec<u32>>>> = (0..SBS.len())
        .map(|k| {
            let row = |s: usize| &maxima[s].rows[k][..];
            CONFIGS
                .iter()
                .map(|&c| select_all(&q, &maxima, row, c))
                .collect()
        })
        .collect();
    drop(maxima);
    eprintln!("selection done, {:.0} s", t0.elapsed().as_secs_f64());
    let mut users: Vec<Vec<usize>> = vec![Vec::new(); q.terms.len()];
    for (i, kept) in q.kept.iter().enumerate() {
        for t in kept {
            users[q.slot(t.0).unwrap()].push(i);
        }
    }

    let totals: Vec<Vec<Mutex<Totals>>> = SBS
        .iter()
        .map(|_| {
            let new = || Totals {
                maxima: vec![Cost::default(); n],
                reads: vec![vec![QueryCost::default(); n]; CONFIGS.len()],
            };
            ALL.iter().map(|_| Mutex::new(new())).collect()
        })
        .collect();
    let done = AtomicUsize::new(0);
    stream(
        a.get("--ciff")?,
        false,
        |id| q.slot(id).is_some(),
        |id, docs, postings| {
            let users = &users[q.slot(id).unwrap()];
            for (k, &sb) in SBS.iter().enumerate() {
                let g = Geometry { docs, sb };
                let index = Occupied::new(g, &postings);
                for (l, layout) in ALL.iter().enumerate() {
                    let mut term = Term::new(g, *layout, &postings, &index);
                    let m = term.maxima();
                    let reads: Vec<Vec<QueryCost>> = selected[k]
                        .iter()
                        .map(|s| users.iter().map(|&i| term.query(&s[i])).collect())
                        .collect();
                    let mut t = totals[k][l].lock().unwrap();
                    for (u, &i) in users.iter().enumerate() {
                        t.maxima[i].add(&m);
                        for (c, r) in reads.iter().enumerate() {
                            add(&mut t.reads[c][i], &r[u]);
                        }
                    }
                }
            }
            let d = 1 + done.fetch_add(1, Ordering::Relaxed);
            if d.is_multiple_of(1000) {
                eprintln!(
                    "{d}/{} terms, {:.0} s",
                    q.terms.len(),
                    t0.elapsed().as_secs_f64()
                );
            }
        },
    )?;

    check_disk()?;
    for (k, &sb) in SBS.iter().enumerate() {
        for (c, config) in CONFIGS.iter().enumerate() {
            let mut out = format!(
                "# Access counts per query, {sb}/1, config {} (k {}, gamma {}, beta {}, mu {}), {n} queries, {docs} documents.\n\
                 # KEPT TERMS ONLY: reads for the query terms that beta drops are not counted (open question).\n\
                 # COUNTS, NOT TIMES. values_decoded = positions + impacts + directory_items, thrown-away ones included.\n\
                 # Modes: cursor = keeps the term's last decoded group between reads; cold = keeps nothing;\n\
                 # cursor_with_empty_pairs = also reads (term, superblock) pairs with no posting, as Parker's loop does.\n\
                 layout\tread\tmode\thow\tmetric\tmean\tmedian\tp99\n",
                config.name, config.k, config.gamma, config.beta, config.mu
            );
            let first = totals[k][0].lock().unwrap();
            let facts: [(&str, Vec<u64>); 5] = [
                (
                    "kept_terms",
                    q.kept.iter().map(|t| t.len() as u64).collect(),
                ),
                (
                    "superblocks_selected",
                    selected[k][c].iter().map(|s| s.len() as u64).collect(),
                ),
                (
                    "occupied_pairs",
                    first.reads[c].iter().map(|r| r.occupied).collect(),
                ),
                (
                    "empty_pairs",
                    first.reads[c].iter().map(|r| r.empty).collect(),
                ),
                (
                    "useful_values",
                    first.reads[c].iter().map(|r| r.useful).collect(),
                ),
            ];
            drop(first);
            for (name, v) in facts {
                let _ = writeln!(out, "(query)\t-\t-\t-\t{name}\t{}", stats(v));
            }
            for (l, layout) in ALL.iter().enumerate() {
                let t = totals[k][l].lock().unwrap();
                let name = layout.format().name();
                let how = layout.maxima_read();
                cost_rows(
                    &mut out,
                    &format!("{name}\tall_maxima\t-\t{}", how.text()),
                    &t.maxima,
                );
                type Get = fn(&QueryCost) -> Cost;
                let modes: [(&str, Get); 3] = [
                    ("cursor", |r| r.cursor),
                    ("cold", |r| r.cold),
                    ("cursor_with_empty_pairs", |r| r.with_empty),
                ];
                for (mode, get) in modes {
                    let v: Vec<Cost> = t.reads[c].iter().map(get).collect();
                    cost_rows(
                        &mut out,
                        &format!("{name}\tone_superblock\t{mode}\town reader"),
                        &v,
                    );
                }
                for (mode, get) in [modes[0], modes[2]] {
                    let sum = |(m, r): (&Cost, &QueryCost)| {
                        let mut s = *m;
                        s.add(&get(r));
                        s
                    };
                    let v: Vec<Cost> = t.maxima.iter().zip(&t.reads[c]).map(sum).collect();
                    let how = match how {
                        MaximaRead::FullDecode => "includes a full decode",
                        MaximaRead::SuperblockLevel => "own readers",
                    };
                    cost_rows(&mut out, &format!("{name}\tboth_reads\t{mode}\t{how}"), &v);
                }
            }
            File::create_new(path(sb, config))?.write_all(out.as_bytes())?;
        }
    }
    eprintln!("done in {:.0} s", t0.elapsed().as_secs_f64());
    Ok(())
}

const TIMING_LABEL: &str =
    "lab replay timing on real access order, kept terms only, not end-to-end search";
const REPEATS: usize = 3;
/// Encoding threads leave the timed core and its hyperthread alone.
const WORKER_CPUS: u64 = 0xfff0;

/// Moves the calling thread to other CPUs than the ones `taskset` gave the process.
fn move_worker() {
    unsafe extern "C" {
        fn sched_setaffinity(pid: i32, size: usize, mask: *const u64) -> i32;
    }
    // SAFETY: pid 0 is this thread and the mask is 8 readable bytes.
    let r = unsafe { sched_setaffinity(0, 8, &WORKER_CPUS) };
    assert_eq!(r, 0, "cannot set the CPU affinity of a worker");
}

/// This thread's line `key` in /proc.
fn status(key: &str) -> String {
    let s = std::fs::read_to_string("/proc/thread-self/status").unwrap_or_default();
    let line = s.lines().find_map(|l| l.strip_prefix(key));
    line.unwrap_or("?")
        .trim_start_matches(':')
        .trim()
        .to_string()
}

fn load_average() -> String {
    let s = std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
    s.split(' ').next().unwrap_or("?").to_string()
}

/// FNV-1a over words.
fn mix(h: u64, x: &[u16]) -> u64 {
    x.iter()
        .fold(h, |h, &v| (h ^ u64::from(v)).wrapping_mul(0x100_0000_01b3))
}

struct Workload {
    q: Queries,
    /// Superblock sizes to time.
    sbs: Vec<u32>,
    /// Bound weights of each query's kept terms.
    weights: Vec<Vec<u8>>,
    /// [geometry][config][query]
    selected: Vec<Vec<Vec<Vec<u32>>>>,
    docs: u32,
}

impl Workload {
    /// Reads the queries and selects their superblocks: every `every`-th query, sizes `sbs`.
    fn new(a: &Args, sbs: &[u32], every: usize) -> Result<Self> {
        let cpus = status("Cpus_allowed_list");
        if cpus != "2" {
            return Err(
                format!("run under `nice -n 10 taskset -c 2`; allowed CPUs are {cpus}").into(),
            );
        }
        if !cfg!(target_feature = "avx2") {
            return Err("build with -C target-cpu=native".into());
        }
        let t0 = Instant::now();
        let (docs, names) = stream(a.get("--ciff")?, true, |_| false, |_, _, _| {})?;
        let q = Queries::load(a.get("--queries")?, &names, CONFIG_A.beta)?.every(every);
        let maxima = collect_maxima(a.get("--ciff")?, &q, sbs)?;
        let selected = (0..sbs.len())
            .map(|k| {
                let row = |s: usize| &maxima[s].rows[k][..];
                CONFIGS
                    .iter()
                    .map(|&c| select_all(&q, &maxima, row, c))
                    .collect()
            })
            .collect();
        eprintln!(
            "{TIMING_LABEL}\n{} queries, {} terms, {:.0} s",
            q.kept.len(),
            q.terms.len(),
            t0.elapsed().as_secs_f64()
        );
        Ok(Self {
            weights: q.kept.iter().map(|k| select::bound_weights(k)).collect(),
            q,
            sbs: sbs.to_vec(),
            selected,
            docs,
        })
    }
}

/// Result of one layout at one geometry and config.
struct Timing {
    name: &'static str,
    /// Per repeat and query: nanoseconds of the maxima read and of the superblock reads.
    ns: Vec<Vec<(u64, u64)>>,
    numbers: Tally,
    /// Hash of every bound and score, equal for all layouts.
    hash: u64,
    bytes: usize,
}

fn time_one<L: Timed>(w: &Workload, stored: &[Stored], k: usize, c: usize) -> Timing {
    let g = Geometry {
        docs: w.docs,
        sb: w.sbs[k],
    };
    let most = w.q.kept.iter().map(Vec::len).max().unwrap_or(0);
    let mut states: Vec<L::State> = (0..most).map(|_| L::state(g)).collect();
    let mut ub = vec![0u16; g.docs.div_ceil(g.sb) as usize];
    let mut numbers = Tally::default();
    let mut hash = 0xcbf2_9ce4_8422_2325;
    let mut ns = Vec::new();
    // Pass 0 checks the answers and counts numbers, pass 1 warms up, the rest are timed.
    for pass in 0..2 + REPEATS {
        let mut times = Vec::with_capacity(w.q.kept.len());
        for (i, kept) in w.q.kept.iter().enumerate() {
            let terms: Vec<(&Stored, u16)> = kept
                .iter()
                .zip(&w.weights[i])
                .map(|(t, &x)| (&stored[w.q.slot(t.0).unwrap()], u16::from(x)))
                .collect();
            ub.fill(0);
            let sel = &w.selected[k][c][i];
            if pass == 0 {
                let n = &mut numbers;
                timed::replay::<L, true>(g, &terms, sel, &mut states, &mut ub, n, |a| {
                    hash = mix(hash, a);
                });
                hash = mix(hash, &ub);
            } else {
                let n = &mut Tally::default();
                let (a, b) =
                    timed::replay::<L, false>(g, &terms, sel, &mut states, &mut ub, n, |_| {});
                times.push((a.as_nanos() as u64, b.as_nanos() as u64));
            }
        }
        if pass > 1 {
            ns.push(times);
        }
    }
    Timing {
        name: L::NAME,
        ns,
        numbers,
        hash,
        bytes: stored.iter().map(Stored::len).sum(),
    }
}

/// Times the registered layouts named in `only` (all of them if `None`).
struct TimeLayouts<'a> {
    a: &'a Args,
    w: &'a Workload,
    only: Option<Vec<&'a str>>,
    /// (geometry, config, result)
    out: Vec<(usize, usize, Timing)>,
    error: Result<()>,
}

impl<'a> TimeLayouts<'a> {
    fn run(
        a: &'a Args,
        w: &'a Workload,
        only: Option<&'a str>,
    ) -> Result<Vec<(usize, usize, Timing)>> {
        let mut v = Self {
            a,
            w,
            only: only.map(|l| l.split(',').collect()),
            out: Vec::new(),
            error: Ok(()),
        };
        readers::each_timed(&mut v);
        v.error?;
        Ok(v.out)
    }
}

impl Visitor for TimeLayouts<'_> {
    fn visit<L: Timed>(&mut self, name: &'static str) {
        if self.error.is_ok() && self.only.as_ref().is_none_or(|l| l.contains(&name)) {
            self.error = time_layout::<L>(self.a, self.w, &mut self.out);
        }
    }
}

fn time_layout<L: Timed>(
    a: &Args,
    w: &Workload,
    out: &mut Vec<(usize, usize, Timing)>,
) -> Result<()> {
    let t0 = Instant::now();
    let format = ALL
        .iter()
        .find(|l| l.format().name() == L::NAME)
        .ok_or_else(|| format!("{}: Timed::NAME is not a registered format", L::NAME))?
        .format();
    let slots: Vec<Mutex<Vec<Stored>>> = w.q.terms.iter().map(|_| Mutex::default()).collect();
    stream(
        a.get("--ciff")?,
        false,
        |id| w.q.slot(id).is_some(),
        |id, docs, postings| {
            let mut v: Vec<Stored> = Vec::new();
            for &sb in &w.sbs {
                let mut s = Stored::new(&format.encode(docs, sb, &postings));
                if let Some(first) = v.first() {
                    s.share(first);
                }
                v.push(s);
            }
            *slots[w.q.slot(id).unwrap()].lock().unwrap() = v;
        },
    )?;
    let mut by_sb: Vec<Vec<Stored>> = w.sbs.iter().map(|_| Vec::new()).collect();
    for s in slots {
        for (k, x) in s.into_inner().unwrap().into_iter().enumerate() {
            by_sb[k].push(x);
        }
    }
    eprintln!("{}: encoded, {:.0} s", L::NAME, t0.elapsed().as_secs_f64());
    for (k, stored) in by_sb.iter().enumerate() {
        for (c, config) in CONFIGS.iter().enumerate() {
            let (load, switches, t1) = (
                load_average(),
                status("nonvoluntary_ctxt_switches"),
                Instant::now(),
            );
            let t = time_one::<L>(w, stored, k, c);
            eprintln!(
                "{} {}/1 {}: {:.0} s, load {load} -> {}, involuntary switches {switches} -> {}, hash {:016x}",
                L::NAME,
                w.sbs[k],
                config.name,
                t1.elapsed().as_secs_f64(),
                load_average(),
                status("nonvoluntary_ctxt_switches"),
                t.hash
            );
            out.push((k, c, t));
        }
    }
    Ok(())
}

/// Median, smallest and largest of the repeats.
fn spread(mut v: Vec<f64>) -> String {
    v.sort_unstable_by(f64::total_cmp);
    format!("{:.2}\t{:.2}\t{:.2}", v[v.len() / 2], v[0], v[v.len() - 1])
}

fn time(a: &Args) -> Result<()> {
    let t0 = Instant::now();
    let dir = Path::new(a.get("--out")?);
    let path = |sb: u32, c: &Config| dir.join(format!("timing_{sb}-1_{}.tsv", c.name));
    for sb in SBS {
        for c in &CONFIGS {
            if path(sb, c).exists() {
                return Err(format!("{} exists, not overwriting", path(sb, c).display()).into());
            }
        }
    }
    let every: usize = a.0.get("--every").map_or(Ok(1), |s| s.parse())?;
    let w = Workload::new(a, &SBS, every)?;
    let n = w.q.kept.len();
    let all = TimeLayouts::run(a, &w, a.0.get("--layouts").map(String::as_str))?;

    check_disk()?;
    for (k, &sb) in SBS.iter().enumerate() {
        for (c, config) in CONFIGS.iter().enumerate() {
            let rows: Vec<&Timing> = all
                .iter()
                .filter(|x| (x.0, x.1) == (k, c))
                .map(|x| &x.2)
                .collect();
            if rows.iter().any(|r| r.hash != rows[0].hash) {
                return Err(
                    format!("{sb}/1 {}: layouts disagree on the scores", config.name).into(),
                );
            }
            let mut out = format!(
                "# {TIMING_LABEL}\n\
                 # {sb}/1, config {} (k {}, gamma {}, beta {}, mu {}), {n} queries, core 2, nice 10, {REPEATS} repeats after a warm-up.\n\
                 # value = median of the repeats; low and high = smallest and largest repeat. numbers = positions + impacts per query.\n\
                 # Empty (term, superblock) pairs are read too, as in Parker's loop. ns_per_number = total time / all numbers decoded.\n\
                 layout\tpart\tmetric\tvalue\tlow\thigh\n",
                config.name, config.k, config.gamma, config.beta, config.mu
            );
            for r in rows {
                type Part = fn(&(u64, u64)) -> u64;
                let parts: [(&str, Part); 3] = [
                    ("all_maxima", |t| t.0),
                    ("one_superblock", |t| t.1),
                    ("both_reads", |t| t.0 + t.1),
                ];
                let numbers = (r.numbers.positions + r.numbers.impacts) as f64;
                for (part, get) in parts {
                    let mut sorted: Vec<Vec<u64>> =
                        r.ns.iter()
                            .map(|rep| rep.iter().map(get).collect())
                            .collect();
                    sorted.iter_mut().for_each(|v| v.sort_unstable());
                    let at = |f: f64| {
                        let i = ((f * n as f64).ceil() as usize).max(1) - 1;
                        spread(sorted.iter().map(|v| v[i] as f64 / 1e3).collect())
                    };
                    let sum = |v: &Vec<u64>| v.iter().sum::<u64>() as f64;
                    let mean = spread(sorted.iter().map(|v| sum(v) / 1e3 / n as f64).collect());
                    let _ = writeln!(out, "{}\t{part}\tmedian_us\t{}", r.name, at(0.5));
                    let _ = writeln!(out, "{}\t{part}\tp99_us\t{}", r.name, at(0.99));
                    let _ = writeln!(out, "{}\t{part}\tmean_us\t{mean}", r.name);
                    if part == "both_reads" {
                        let per = spread(sorted.iter().map(|v| sum(v) / numbers).collect());
                        let _ = writeln!(out, "{}\t{part}\tns_per_number\t{per}", r.name);
                    }
                }
                for (metric, x) in [
                    ("positions_per_query", r.numbers.positions as f64 / n as f64),
                    ("impacts_per_query", r.numbers.impacts as f64 / n as f64),
                    ("stored_bytes_of_kept_terms", r.bytes as f64),
                ] {
                    let _ = writeln!(
                        out,
                        "{}\tboth_reads\t{metric}\t{x:.1}\t{x:.1}\t{x:.1}",
                        r.name
                    );
                }
            }
            File::create_new(path(sb, config))?.write_all(out.as_bytes())?;
        }
    }
    eprintln!("done in {:.0} s", t0.elapsed().as_secs_f64());
    Ok(())
}

/// The geometry the night job times.
const NIGHT_SB: u32 = 64;
const NIGHT_LABEL: &str = "lab replay, kept terms only";
const TIMING_HEADER: &str = "date\ttask_id\tbranch\tcommit\tmethod\tgeometry\tconfig\tdataset\tqueries\t\
    median_us\tp99_us\tns_per_number\tsimdbp_median_us\tvs_simdbp\tfits_within_10pct\t\
    maxima_median_us\tsuperblock_median_us\tlabel\tnotes";

/// A number worked out from one repeat (its times per query).
type OfRepeat<'a> = dyn Fn(&[(u64, u64)]) -> f64 + 'a;

fn night(a: &Args) -> Result<()> {
    let t0 = Instant::now();
    let name = a.get("--format")?;
    if !ALL.iter().any(|l| l.format().name() == name) {
        return Err(format!("no reader registered for {name} (src/access/readers/)").into());
    }
    let dataset = a.get("--dataset")?;
    let want = CONFIGS
        .iter()
        .map(|c| answers::find(dataset, NIGHT_SB, c.name))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| format!("no frozen answers for dataset {dataset}"))?;
    let timing = Path::new(a.get("--timing")?);
    let who = [a.get("--task")?, a.get("--branch")?, a.get("--commit")?].join("\t");

    let w = Workload::new(a, &[NIGHT_SB], 1)?;
    let n = w.q.kept.len();
    let all = TimeLayouts::run(a, &w, Some(name))?;
    if all.len() != CONFIGS.len() {
        return Err(format!("{name}: {} results, expected {}", all.len(), CONFIGS.len()).into());
    }
    let date = Command::new("date").arg("+%F %H:%M").output()?.stdout;
    let date = String::from_utf8(date)?;
    let mut rows = String::new();
    for ((_, c, t), want) in all.iter().zip(want) {
        let config = CONFIGS[*c].name;
        if (w.docs, n) != (want.docs, want.queries) {
            return Err(format!(
                "{dataset}: {} documents and {n} queries, not the data of the frozen answers",
                w.docs
            )
            .into());
        }
        if t.hash != want.hash {
            return Err(format!(
                "{name} {NIGHT_SB}/1 {config}: WRONG ANSWERS, hash {:016x}, expected {:016x}",
                t.hash, want.hash
            )
            .into());
        }
        let numbers = (t.numbers.positions + t.numbers.impacts) as f64;
        // Median over the repeats of `f` of one repeat, with the smallest and largest.
        let over = |f: &OfRepeat| {
            let mut v: Vec<f64> = t.ns.iter().map(|r| f(r)).collect();
            v.sort_unstable_by(f64::total_cmp);
            (v[v.len() / 2], v[0], v[v.len() - 1])
        };
        let rank = |q: f64, get: fn(&(u64, u64)) -> u64| {
            over(&move |r| {
                let mut v: Vec<u64> = r.iter().map(get).collect();
                v.sort_unstable();
                v[((q * n as f64).ceil() as usize).max(1) - 1] as f64 / 1e3
            })
        };
        let (median, low, high) = rank(0.5, |t| t.0 + t.1);
        let p99 = rank(0.99, |t| t.0 + t.1).0;
        let per = over(&|r| r.iter().map(|t| t.0 + t.1).sum::<u64>() as f64 / numbers).0;
        let versus = match want.simdbp_median_us {
            Some(us) => {
                let fits = if median <= answers::TARGET * us {
                    "yes"
                } else {
                    "no"
                };
                format!("{us:.2}\t{:.3}\t{fits}", median / us)
            }
            None => "NA\tNA\tNA".to_string(),
        };
        let _ = writeln!(
            rows,
            "{}\t{who}\t{name}\t{NIGHT_SB}/1\t{config}\t{dataset}\t{n}\t{median:.2}\t{p99:.2}\t{per:.3}\t{versus}\t{:.2}\t{:.2}\t{NIGHT_LABEL}\t\
             low_us={low:.2};high_us={high:.2};repeats={REPEATS};load={};hash={:016x};bench=bs1_access",
            date.trim(),
            rank(0.5, |t| t.0).0,
            rank(0.5, |t| t.1).0,
            load_average(),
            t.hash
        );
    }
    check_disk()?;
    if !timing.exists() {
        rows.insert_str(0, &format!("{TIMING_HEADER}\n"));
    }
    File::options()
        .create(true)
        .append(true)
        .open(timing)?
        .write_all(rows.as_bytes())?;
    print!("{rows}");
    eprintln!("timing done in {:.0} s", t0.elapsed().as_secs_f64());
    Ok(())
}

struct Args(HashMap<String, String>);
impl Args {
    fn get(&self, name: &str) -> Result<&str> {
        Ok(self.0.get(name).ok_or(format!("{name} is required"))?)
    }
}

fn main() -> Result<()> {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let (command, flags) = raw
        .split_first()
        .ok_or("usage: bs1_access validate|run|time|night --flag value ...")?;
    if !flags.len().is_multiple_of(2) {
        return Err("flags come in --name value pairs".into());
    }
    let a = Args(
        flags
            .chunks(2)
            .map(|kv| (kv[0].clone(), kv[1].clone()))
            .collect(),
    );
    check_disk()?;
    match command.as_str() {
        "validate" => {
            if !validate(&a)? {
                return Err("VALIDATION BELOW 99 %: stop".into());
            }
            println!("VALIDATION PASSED (at least 99 %)");
        }
        "run" => run(&a)?,
        "time" => time(&a)?,
        "night" => night(&a)?,
        other => return Err(format!("unknown command {other}").into()),
    }
    Ok(())
}
