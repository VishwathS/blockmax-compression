//! Writes `src/lab/query_traffic.bin`: hashes of the terms that held-in queries use most.
//!
//! nice -n 10 query_traffic --ciff P --queries P --out FILE
//!
//! Same rule as hp-lab's mix (`hp-lab/src/index/mix.rs`): held-in = the lower half of the
//! query ids; a term's traffic = the number of held-in queries that contain it; ties go to the
//! lower term id. The term sets are compared with the hashes recorded in checkpoints/L2.md.

use codecs::access::ciff;
use codecs::lab::query_traffic::{TOP_1, TOP_5, TOP_20, fingerprint};
use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::fs::File;
use std::io::{BufReader, Write};

const RECORDED: [(usize, u64); 3] = [
    (TOP_1, 0x5c87e30bebdadbd8),
    (TOP_5, 0xc364b500d56b380e),
    (TOP_20, 0xfed3620c7be6db53),
];

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |name: &str| -> Result<&String, String> {
        let at = args.iter().position(|a| a == name);
        at.and_then(|i| args.get(i + 1))
            .ok_or_else(|| format!("missing {name}"))
    };

    let text = std::fs::read_to_string(arg("--queries")?)?;
    let mut queries: Vec<(u64, &str)> = Vec::new();
    for line in text.lines() {
        let (id, words) = line.split_once(':').ok_or("a query line has no ':'")?;
        queries.push((id.trim().parse()?, words));
    }
    queries.sort_by_key(|q| q.0);
    let mut traffic: HashMap<&str, u32> = HashMap::new();
    for (_, words) in &queries[..queries.len() / 2] {
        for word in words.split_whitespace().collect::<HashSet<_>>() {
            *traffic.entry(word).or_default() += 1;
        }
    }

    let mut input = BufReader::with_capacity(1 << 20, File::open(arg("--ciff")?)?);
    let (terms, docs) = ciff::header(&ciff::message(&mut input, 1 << 20)?)?;
    let mut seen = HashSet::new();
    let mut repeated = HashSet::new();
    let mut busy: Vec<(u32, u32, u64)> = Vec::new(); // traffic, term id, hash
    for id in 0..terms as u32 {
        let bytes = ciff::message(&mut input, 32 * docs as usize)?;
        let hash = fingerprint(&ciff::postings(&bytes, docs)?);
        if !seen.insert(hash) {
            repeated.insert(hash);
        }
        if let Some(&n) = traffic.get(ciff::term_name(&bytes)?) {
            busy.push((n, id, hash));
        }
    }
    println!(
        "{terms} terms, {} different hashes, {} terms in held-in queries",
        seen.len(),
        busy.len()
    );
    busy.sort_unstable_by_key(|&(n, id, _)| (std::cmp::Reverse(n), id));

    for (count, recorded) in RECORDED {
        let mut ids: Vec<u32> = busy[..count].iter().map(|b| b.1).collect();
        ids.sort_unstable();
        let set = ids.iter().fold(0xcbf29ce484222325u64, |h, &t| {
            (h ^ u64::from(t)).wrapping_mul(0x100000001b3)
        });
        println!(
            "top {count}: lowest traffic {}, set {set:016x}",
            busy[count - 1].0
        );
        if set != recorded {
            return Err(format!("top {count}: L2.md has set {recorded:016x}").into());
        }
    }
    if busy[..TOP_20].iter().any(|b| repeated.contains(&b.2)) {
        return Err("a busy term has the same hash as another term".into());
    }
    let table: Vec<u8> = busy[..TOP_20]
        .iter()
        .flat_map(|b| b.2.to_le_bytes())
        .collect();
    File::create_new(arg("--out")?)?.write_all(&table)?;
    Ok(())
}
