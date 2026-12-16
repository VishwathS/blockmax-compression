//! FROZEN block-size-one benchmark (listed in ~/lsp-work/orch/FROZEN.sha256; never edit it
//! in an experiment). It streams the CIFF one term at a time, encodes each term's two levels
//! with ONE registered format (`codecs::bs1::formats`), and measures:
//! - exact stored bytes of both levels (the lengths of the format's byte vectors, so every
//!   header and directory is counted; the term dictionary / outer container is excluded),
//! - bits per nonzero posting,
//! - a lossless round trip of EVERY term at every superblock size (decoded one term later,
//!   from a fresh copy of the bytes, so a format cannot pass by remembering its input).
//!
//! It appends one row per superblock size to results.tsv itself (only when the whole scan
//! finished) and writes a JSON summary. CIFF parsing is copied from examples/bs1.rs.
//!
//! usage: bs1_bench --format NAME --ciff PATH --dataset LABEL --task ID --branch B --commit C
//!                  --results results.tsv --summary summary.json [--sb 32,64,128] [--sleep-secs N]
use codecs::bs1::{Bs1Format, Check, Encoded, Posting, check_roundtrip, formats};
use std::error::Error;
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const DISK_FLOOR: u64 = 30_000_000_000;
pub const RESULTS_HEADER: &str = "date\ttask_id\tbranch\tcommit\tmethod\tgeometry\tdataset\ttotal_bytes\tbits_per_posting\troundtrip_all_terms\tdecode_proxy_ns\tnotes";

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

// ---- CIFF (protobuf) streaming, as in examples/bs1.rs ----
fn varint(input: &mut impl Read) -> io::Result<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let mut byte = [0];
        input.read_exact(&mut byte)?;
        if shift == 63 && byte[0] > 1 {
            return Err(invalid("protobuf varint overflow"));
        }
        value |= u64::from(byte[0] & 127) << shift;
        if byte[0] < 128 {
            return Ok(value);
        }
    }
    Err(invalid("unterminated protobuf varint"))
}

fn take<'a>(input: &mut &'a [u8], length: usize) -> io::Result<&'a [u8]> {
    let (value, rest) = input
        .split_at_checked(length)
        .ok_or_else(|| invalid("truncated protobuf field"))?;
    *input = rest;
    Ok(value)
}

fn message<'a>(input: &mut impl Read, buffer: &'a mut Vec<u8>, max: usize) -> io::Result<&'a [u8]> {
    let length = usize::try_from(varint(input)?).map_err(|_| invalid("message length overflow"))?;
    if length > max {
        return Err(invalid("CIFF message exceeds the expected size limit"));
    }
    buffer.resize(length, 0);
    input.read_exact(buffer)?;
    Ok(buffer)
}

enum Field<'a> {
    Int(u64),
    Bytes(&'a [u8]),
    Other,
}

fn field<'a>(input: &mut &'a [u8]) -> io::Result<(u64, Field<'a>)> {
    let tag = varint(input)?;
    let value = match tag & 7 {
        0 => Field::Int(varint(input)?),
        1 => {
            take(input, 8)?;
            Field::Other
        }
        2 => {
            let length =
                usize::try_from(varint(input)?).map_err(|_| invalid("field length overflow"))?;
            Field::Bytes(take(input, length)?)
        }
        5 => {
            take(input, 4)?;
            Field::Other
        }
        _ => return Err(invalid("unsupported protobuf wire type")),
    };
    Ok((tag >> 3, value))
}

fn header(mut bytes: &[u8]) -> io::Result<(usize, usize)> {
    let (mut version, mut terms, mut docs) = (0, 0, 0);
    while !bytes.is_empty() {
        if let (number, Field::Int(value)) = field(&mut bytes)? {
            match number {
                1 => version = value,
                2 => terms = value,
                3 => docs = value,
                _ => {}
            }
        }
    }
    if version != 1 || terms == 0 || docs == 0 || docs > u64::from(u32::MAX) {
        return Err(invalid("expected a nonempty CIFF v1 header"));
    }
    Ok((terms as usize, docs as usize))
}

/// Nonzero postings of one term, validated (sorted, unique, in range, df matches).
fn term(mut bytes: &[u8], docs: usize) -> Result<Vec<Posting>> {
    let (mut name_seen, mut df, mut doc, mut previous) = (false, 0, 0u32, None);
    let mut nonzero = Vec::new();
    let mut count = 0;
    while !bytes.is_empty() {
        match field(&mut bytes)? {
            (1, Field::Bytes(_)) => name_seen = true,
            (2, Field::Int(length)) => {
                df = usize::try_from(length)?;
                if df > docs {
                    return Err(invalid("term frequency exceeds document count").into());
                }
                nonzero.reserve(df);
            }
            (4, Field::Bytes(mut posting)) => {
                let (mut delta, mut value) = (0, 0);
                while !posting.is_empty() {
                    match field(&mut posting)? {
                        (1, Field::Int(n)) => delta = u32::try_from(n)?,
                        (2, Field::Int(n)) => value = u8::try_from(n)?,
                        _ => {}
                    }
                }
                doc = doc
                    .checked_add(delta)
                    .ok_or_else(|| invalid("document ID overflow"))?;
                if doc as usize >= docs || previous.is_some_and(|p| p >= doc) {
                    return Err(invalid("non-increasing or out-of-range document ID").into());
                }
                previous = Some(doc);
                count += 1;
                if value != 0 {
                    nonzero.push((doc, value));
                }
            }
            _ => {}
        }
    }
    if !name_seen || count != df {
        return Err(invalid("term name missing or df does not match the posting count").into());
    }
    Ok(nonzero)
}

// ---- helpers ----
fn free_bytes(destination: &Path) -> Result<u64> {
    let output = Command::new("df")
        .env("LC_ALL", "C")
        .args(["-B1", "--output=avail", "--"])
        .arg(destination)
        .output()?;
    if !output.status.success() {
        return Err(invalid("cannot check free space").into());
    }
    Ok(std::str::from_utf8(&output.stdout)?
        .split_whitespace()
        .last()
        .ok_or_else(|| invalid("empty df output"))?
        .parse()?)
}

fn now() -> String {
    Command::new("date")
        .arg("+%Y-%m-%d %H:%M")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "?".into())
}

struct Args {
    format: String,
    ciff: String,
    dataset: String,
    task: String,
    branch: String,
    commit: String,
    results: String,
    summary: String,
    sbs: Vec<u32>,
    sleep_secs: u64,
}

fn parse_args() -> Result<Args> {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if !raw.len().is_multiple_of(2) {
        return Err(invalid("flags come in --name value pairs").into());
    }
    let mut a = Args {
        format: String::new(),
        ciff: String::new(),
        dataset: String::new(),
        task: String::new(),
        branch: String::new(),
        commit: String::new(),
        results: String::new(),
        summary: String::new(),
        sbs: vec![64],
        sleep_secs: 0,
    };
    for kv in raw.chunks(2) {
        let v = kv[1].clone();
        match kv[0].as_str() {
            "--format" => a.format = v,
            "--ciff" => a.ciff = v,
            "--dataset" => a.dataset = v,
            "--task" => a.task = v,
            "--branch" => a.branch = v,
            "--commit" => a.commit = v,
            "--results" => a.results = v,
            "--summary" => a.summary = v,
            "--sb" => {
                a.sbs = v
                    .split(',')
                    .map(|s| s.parse::<u32>())
                    .collect::<std::result::Result<_, _>>()?;
                if a.sbs.is_empty() || a.sbs.iter().any(|s| ![32, 64, 128].contains(s)) {
                    return Err(invalid("--sb takes a comma list of 32, 64, 128").into());
                }
            }
            "--sleep-secs" => a.sleep_secs = v.parse()?,
            other => return Err(invalid(&format!("unknown flag {other}")).into()),
        }
    }
    for (name, v) in [
        ("--format", &a.format),
        ("--ciff", &a.ciff),
        ("--dataset", &a.dataset),
        ("--task", &a.task),
        ("--branch", &a.branch),
        ("--commit", &a.commit),
        ("--results", &a.results),
        ("--summary", &a.summary),
    ] {
        if v.is_empty() || v.contains('\t') || v.contains('\n') {
            return Err(invalid(&format!("{name} is required (no tabs/newlines)")).into());
        }
    }
    Ok(a)
}

/// Runs a format call, turning a panic into None.
fn guarded<T>(f: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(f)).ok()
}

#[derive(Default)]
struct Totals {
    blocks: u64,
    superblocks: u64,
    failures: u64,
    first_failures: Vec<String>,
}

fn verify(
    f: &dyn Bs1Format,
    docs: u32,
    sb: u32,
    id: usize,
    postings: &[Posting],
    enc: Encoded,
    t: &mut Totals,
) {
    let fresh = Encoded {
        blocks: enc.blocks.to_vec(),
        superblocks: enc.superblocks.to_vec(),
    };
    drop(enc);
    let outcome = guarded(|| check_roundtrip(f, docs, sb, postings, &fresh));
    if outcome != Some(Check::Ok) {
        t.failures += 1;
        if t.first_failures.len() < 5 {
            t.first_failures.push(format!(
                "term {id} sb {sb}: {:?}",
                outcome.map_or("panic".into(), |c| format!("{c:?}"))
            ));
        }
    }
}

fn main() -> Result<()> {
    let a = parse_args()?;
    let f = formats::by_name(&a.format).ok_or_else(|| {
        let names: Vec<_> = formats::ALL.iter().map(|f| f.name()).collect();
        invalid(&format!(
            "unknown format {:?}; registered: {names:?}",
            a.format
        ))
    })?;
    // results.tsv must exist with exactly the expected header.
    let first = BufReader::new(File::open(&a.results)?)
        .lines()
        .next()
        .transpose()?
        .unwrap_or_default();
    if first != RESULTS_HEADER {
        return Err(invalid("results.tsv header differs from the frozen header").into());
    }
    let out_dir = Path::new(&a.summary).parent().unwrap_or(Path::new("."));
    if free_bytes(out_dir)? < DISK_FLOOR {
        return Err(invalid("bs1_bench: below 30 GB free, not starting").into());
    }
    let mut summary = File::create_new(&a.summary)?; // never overwrite
    if a.sleep_secs > 0 {
        eprintln!("bs1_bench: --sleep-secs {} (test aid)", a.sleep_secs);
        std::thread::sleep(Duration::from_secs(a.sleep_secs));
    }
    std::panic::set_hook(Box::new(|_| {})); // format panics are counted, not printed

    let start = Instant::now();
    let mut input = BufReader::with_capacity(1 << 20, File::open(&a.ciff)?);
    let mut buffer = Vec::new();
    let (terms, docs) = header(message(&mut input, &mut buffer, 1 << 20)?)?;
    let docs32 = docs as u32;
    eprintln!(
        "bs1_bench: format {} | {} terms, {} docs | sb {:?}",
        f.name(),
        terms,
        docs,
        a.sbs
    );
    let limit = docs
        .checked_mul(32)
        .ok_or_else(|| invalid("limit overflow"))?;
    let mut totals: Vec<Totals> = a.sbs.iter().map(|_| Totals::default()).collect();
    let mut postings_total = 0u64;
    let mut pending: Option<(usize, Vec<Posting>, Vec<Encoded>)> = None;
    let mut checked = Instant::now();
    for id in 0..terms {
        if checked.elapsed() >= Duration::from_secs(5) {
            if free_bytes(out_dir)? < DISK_FLOOR {
                return Err(invalid("bs1_bench: below 30 GB free, stopped").into());
            }
            checked = Instant::now();
        }
        let postings = term(message(&mut input, &mut buffer, limit)?, docs)?;
        postings_total += postings.len() as u64;
        let mut encs = Vec::with_capacity(a.sbs.len());
        for (k, &sb) in a.sbs.iter().enumerate() {
            let enc = guarded(|| f.encode(docs32, sb, &postings)).unwrap_or_default();
            totals[k].blocks += enc.blocks.len() as u64;
            totals[k].superblocks += enc.superblocks.len() as u64;
            encs.push(enc);
        }
        // Decode the PREVIOUS term only now, after this term was encoded.
        if let Some((pid, pp, pencs)) = pending.take() {
            for ((k, &sb), enc) in a.sbs.iter().enumerate().zip(pencs) {
                verify(f, docs32, sb, pid, &pp, enc, &mut totals[k]);
            }
        }
        pending = Some((id, postings, encs));
        if id % 2048 == 0 {
            eprintln!(
                "bs1_bench: {}/{} terms, {:.0} s",
                id + 1,
                terms,
                start.elapsed().as_secs_f64()
            );
        }
    }
    if let Some((pid, pp, pencs)) = pending.take() {
        for ((k, &sb), enc) in a.sbs.iter().enumerate().zip(pencs) {
            verify(f, docs32, sb, pid, &pp, enc, &mut totals[k]);
        }
    }
    let wall = start.elapsed().as_secs_f64();

    let date = now();
    let mut rows = String::new();
    let mut json_rows = Vec::new();
    for (&sb, t) in a.sbs.iter().zip(&totals) {
        let total = t.blocks + t.superblocks;
        let bpp = if postings_total == 0 {
            0.0
        } else {
            total as f64 * 8.0 / postings_total as f64
        };
        let rt = if t.failures == 0 {
            "yes".to_string()
        } else {
            format!("no:{}/{}", t.failures, terms)
        };
        rows.push_str(&format!(
            "{date}\t{}\t{}\t{}\t{}\t{sb}/1\t{}\t{total}\t{bpp:.4}\t{rt}\tNA\tblocks={};superblocks={};terms={terms};postings={postings_total};wall_s={wall:.1};bench=bs1_bench;excl_term_dictionary\n",
            a.task, a.branch, a.commit, f.name(), a.dataset, t.blocks, t.superblocks
        ));
        json_rows.push(format!(
            "{{\"geometry\":\"{sb}/1\",\"total_bytes\":{total},\"block_bytes\":{},\"superblock_bytes\":{},\"bits_per_posting\":{bpp:.4},\"roundtrip_failures\":{},\"first_failures\":{:?}}}",
            t.blocks, t.superblocks, t.failures, t.first_failures
        ));
        eprintln!("bs1_bench: {sb}/1 total {total} B ({bpp:.4} bits/posting), round trip {rt}");
    }
    OpenOptions::new()
        .append(true)
        .open(&a.results)?
        .write_all(rows.as_bytes())?;
    writeln!(
        summary,
        "{{\"format\":\"{}\",\"describe\":{:?},\"task\":\"{}\",\"commit\":\"{}\",\"dataset\":\"{}\",\"terms\":{terms},\"docs\":{docs},\"postings\":{postings_total},\"wall_s\":{wall:.1},\"rows\":[{}]}}",
        f.name(),
        f.describe(),
        a.task,
        a.commit,
        a.dataset,
        json_rows.join(",")
    )?;
    eprintln!("bs1_bench: DONE in {wall:.1} s");
    Ok(())
}
