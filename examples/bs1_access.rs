//! Access simulator for block size one (see `src/access/` and `research/simulator_plan.md`).
//!
//! bs1_access validate --ciff P --queries P --grid P._superblocks.bin --trace P
//!     Compares the superblock selection at 128-document superblocks with a trace of real search.
//! bs1_access run --ciff P --queries P --out DIR
//!     Writes DIR/access_<geometry>_<config>.tsv for 32/1, 64/1 and 128/1 and configs A and C.
use codecs::access::probe::Cost;
use codecs::access::readers::ALL;
use codecs::access::select::{self, CONFIG_A, CONFIG_C, Config, QueryTerm};
use codecs::access::{Geometry, MaximaRead, Occupied, QueryCost, Term, ciff};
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
        .ok_or("usage: bs1_access validate|run --flag value ...")?;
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
        other => return Err(format!("unknown command {other}").into()),
    }
    Ok(())
}
