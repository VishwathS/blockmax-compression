//! Which superblocks a query reads: a copy of the superblock stage of Parker's search.
//!
//! Line numbers refer to `hierarchical_pruning/src/`. This follows the **SIMDBP path**
//! (`Compression::SIMDBP`), whose arithmetic and comparisons are all unsigned 16-bit:
//! bounds in `query/live_block.rs:121` (`compute_upper_bounds_simdbp`, saturating add at
//! 576-584) and selection in `search.rs:1283-1330` on `u16`. The raw path's signed check
//! (`_mm256_cmpgt_epi16`, `live_block.rs:1003` on) belongs to the later block stage and is
//! not copied.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

/// Search parameters.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub name: &'static str,
    pub k: usize,
    pub gamma: usize,
    pub beta: f32,
    pub mu: f32,
}

pub const CONFIG_A: Config = Config {
    name: "A",
    k: 1000,
    gamma: 1000,
    beta: 0.3333,
    mu: 0.0001,
};
pub const CONFIG_C: Config = Config {
    name: "C",
    k: 10,
    gamma: 250,
    beta: 0.3333,
    mu: 0.0001,
};

/// A query term: (term id, weight).
pub type QueryTerm = (u32, u32);

/// Largest term weight (`query/mod.rs`, `MAX_TERM_WEIGHT`).
const MAX_TERM_WEIGHT: u32 = 128;

/// Parses one `qid: token token ...` line (`query/mod.rs`, `cursors_from_query_text`): the
/// weight is the token's count, rescaled if any count is above 128. Tokens the index does
/// not know are dropped after the rescaling. Sorted by term id (`--stable-term-order`).
pub fn parse_query(line: &str, ids: &HashMap<String, u32>) -> Option<(String, Vec<QueryTerm>)> {
    let (qid, text) = line.split_once(':')?;
    let mut counts: HashMap<&str, u32> = HashMap::new();
    for t in text.split_whitespace() {
        *counts.entry(t).or_insert(0) += 1;
    }
    let max = counts.values().copied().max()?;
    if max > MAX_TERM_WEIGHT {
        let scale = MAX_TERM_WEIGHT as f32 / max as f32;
        for c in counts.values_mut() {
            *c = (*c as f32 * scale).ceil() as u32;
        }
    }
    let mut terms: Vec<QueryTerm> = counts
        .into_iter()
        .filter_map(|(t, w)| Some((*ids.get(t)?, w)))
        .collect();
    terms.sort_unstable();
    Some((qid.trim().to_string(), terms))
}

/// The terms beta keeps, heaviest first, ties by term id (`search.rs:586-589`).
pub fn kept_terms(query: &[QueryTerm], beta: f32) -> Vec<QueryTerm> {
    let keep = (query.len() as f32 * beta).ceil() as usize;
    let mut q = query.to_vec();
    q.sort_by_key(|t| std::cmp::Reverse(t.1)); // stable
    q.truncate(keep);
    q
}

/// Weights used for bounds: scaled to at most 32 and rounded up (`search.rs:591-627`).
pub fn bound_weights(kept: &[QueryTerm]) -> Vec<u8> {
    let max = kept.iter().map(|t| t.1).max().unwrap_or(0);
    let scale = if max > 32 { 32.0 / max as f32 } else { 1.0 };
    kept.iter()
        .map(|t| (t.1 as f32 * scale).ceil() as u8)
        .collect()
}

/// Starting threshold (`search.rs:678-687`). `kth[i]` is the k-th largest impact of kept
/// term `i`, 0 if it has fewer than k postings (`index/inverted_index.rs`).
pub fn start_threshold(kth: &[u8], weights: &[u8]) -> u16 {
    let max = kth
        .iter()
        .zip(weights)
        .map(|(&s, &w)| u32::from(s) * u32::from(w))
        .max();
    max.unwrap_or(0) as u16
}

/// Superblock bounds: sum of maximum x weight, saturating at 65535.
pub fn bounds(rows: &[&[u8]], weights: &[u8], out: &mut Vec<u16>) {
    out.clear();
    out.resize(rows.first().map_or(0, |r| r.len()), 0);
    for (row, &w) in rows.iter().zip(weights) {
        for (ub, &m) in out.iter_mut().zip(*row) {
            *ub = ub.saturating_add(u16::from(m).wrapping_mul(u16::from(w)));
        }
    }
}

/// `query/topk_heap.rs`: ordered by score only, smallest on top, so which of several tied
/// superblocks survives depends on `BinaryHeap`. Copied to keep the same survivors.
#[derive(Clone, Copy)]
struct Entry {
    id: u32,
    score: u16,
}
impl Ord for Entry {
    fn cmp(&self, o: &Self) -> Ordering {
        o.score.cmp(&self.score)
    }
}
impl PartialOrd for Entry {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl PartialEq for Entry {
    fn eq(&self, o: &Self) -> bool {
        self.score == o.score
    }
}
impl Eq for Entry {}

struct TopK {
    heap: BinaryHeap<Entry>,
    threshold: u16,
    k: usize,
}
impl TopK {
    fn insert(&mut self, id: u32, score: u16) {
        if score <= self.threshold {
            return;
        }
        self.heap.push(Entry { id, score });
        if self.heap.len() > self.k {
            self.heap.pop();
        }
        if self.heap.len() == self.k {
            self.threshold = self.heap.peek().unwrap().score;
        }
    }
}

/// The selected superblocks in increasing order (`search.rs:1283-1330`).
pub fn select(ubs: &[u16], threshold: u16, gamma: usize, mu: f32) -> Vec<u32> {
    let mut filter: Vec<u32> = Vec::with_capacity(gamma);
    if ubs.len() <= gamma {
        filter.extend(0..ubs.len() as u32);
    } else if ubs.len() < 50000 && mu < 0.001 && gamma > 300 {
        let mut e: Vec<(usize, u16)> = ubs.iter().copied().enumerate().collect();
        let (_, _, top) = e.select_nth_unstable_by(ubs.len() - gamma, |a, b| a.1.cmp(&b.1));
        filter.extend(top.iter().map(|x| x.0 as u32));
    } else {
        let want = if (mu - 1.0).abs() < 0.001 { 1 } else { gamma };
        let mut top = TopK {
            heap: BinaryHeap::with_capacity(want + 1),
            threshold,
            k: want,
        };
        // Saturating cast, so with a small mu this is 65535 and nothing is above it.
        let always = (f32::from(threshold) / mu) as u16;
        for (id, &ub) in ubs.iter().enumerate() {
            if ub > always {
                filter.push(id as u32);
            } else {
                top.insert(id as u32, ub);
            }
        }
        let sure = filter.len();
        if sure < want {
            for _ in 0..sure {
                top.heap.pop();
            }
            for _ in sure..want {
                match top.heap.pop() {
                    Some(e) if e.score > threshold => filter.push(e.id),
                    Some(_) => {}
                    None => break,
                }
            }
        }
    }
    filter.sort_unstable();
    filter
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_text_to_weights() {
        let ids: HashMap<String, u32> = [("a", 5), ("b", 2), ("c", 9)]
            .map(|(t, i)| (t.to_string(), i))
            .into();
        let (qid, q) = parse_query("77: a b a zzz c c a", &ids).unwrap();
        assert_eq!(
            (qid.as_str(), &q[..]),
            ("77", &[(2, 1), (5, 3), (9, 2)][..])
        );
        // ceil(3 x 0.3333) = 1, ceil(3 x 0.34) = 2; ties keep the smaller id.
        assert_eq!(kept_terms(&q, 0.3333), [(5, 3)]);
        assert_eq!(kept_terms(&[(1, 4), (2, 7), (3, 7)], 0.5), [(2, 7), (3, 7)]);
        // 256 copies of an unknown token still set the scale: 3 x 128/256 = 1.5 -> 2.
        let long = format!("1: a a a {}", "zzz ".repeat(256));
        assert_eq!(parse_query(&long, &ids).unwrap().1, [(5, 2)]);
    }

    #[test]
    fn weights_and_threshold() {
        assert_eq!(bound_weights(&[(0, 32), (1, 1)]), [32, 1]);
        assert_eq!(bound_weights(&[(0, 64), (1, 3), (2, 1)]), [32, 2, 1]);
        assert_eq!(start_threshold(&[200, 0, 10], &[32, 32, 1]), 6400);
        assert_eq!(start_threshold(&[], &[]), 0);
    }

    #[test]
    fn bounds_saturate() {
        let row = [255u8, 1];
        let mut out = Vec::new();
        bounds(&[&row[..]; 9], &[32; 9], &mut out);
        assert_eq!(out, [65535, 288]);
    }

    #[test]
    fn unsigned_scores_threshold_and_ties() {
        // Scores above 32767 would be negative in a signed compare.
        let mut ubs = vec![100u16; 60000];
        ubs[7] = 40000;
        ubs[59999] = 65535;
        ubs[30000] = 101;
        assert_eq!(select(&ubs, 100, 10, 1e-4), [7, 30000, 59999]); // strictly above
        // More ties than room: exactly gamma survive, and the clear winners are among them.
        let s = select(&ubs, 99, 10, 1e-4);
        assert_eq!(s.len(), 10);
        assert!([7, 30000, 59999].iter().all(|x| s.contains(x)));
        assert!(s.is_sorted());
        // Threshold 0: `always` is 0, so every nonzero bound is taken.
        let mut few = vec![0u16; 60000];
        few[3] = 1;
        few[4] = 2;
        assert_eq!(select(&few, 0, 1, 1e-4), [3, 4]);
        assert_eq!(select(&[0, 0, 5], 9, 10, 1e-4), [0, 1, 2]); // fewer than gamma
    }
}
