//! K: replays the block-level reads that Parker's search really makes (traces written by
//! hp-lab `search --trace-reads`) against a lab codec, with per-term caching like a real
//! search cursor.
//!
//! Trace format (hp-lab `src/query/trace.rs`, little endian):
//! ```text
//! header: b"HPTRACE1", u32 version = 1, u32 max_queries
//! record: u32 query index, u16 n_terms, u32 n_windows, u8 leftover,
//!         u16 term id × n_terms, u32 window id × n_windows
//! ```
//! Search reads, for each window w of the (sorted) filter, window w of every kept term in
//! order: `for w in windows { for t in terms { read(t, w) } }`. Group = w / 16.
//!
//! Policies (per query, every term has its own state, reset at the start of the query):
//! - [`Policy::Window`]: `decode_window` on every read (no reuse; the F–I lab cost, but in
//!   search order);
//! - [`Policy::Group`]: on the first read of a group, `decode_group` into a 256-value buffer;
//!   later windows of the same group come from the buffer (Parker's SIMDBP `decompress_block`
//!   cache, generalised);
//! - [`Policy::Adaptive`]: `decode_window` on the first read of a group, `decode_group` on the
//!   second, buffer after that.
//!
//! With `prefetch`, each read also calls `prefetch_group` for the term's group two windows
//! ahead (when it differs from the current and the last prefetched group), as Parker's
//! SIMDBP loop does with `prefetch_dist = 2`.
//!
//! Every read is consumed the way the block-bound loop consumes it: a saturating
//! `ub += value × weight` into a 16-lane accumulator per window (weights are synthetic:
//! `1 + j % 7` for the j-th term). The per-window accumulators are folded into a checksum,
//! so a wrong decode shows up as a checksum mismatch against [`reference_checksum`].

use std::hint::black_box;

use super::{GROUP, LabCodec, WINDOW};

pub const MAGIC: &[u8; 8] = b"HPTRACE1";
const WIN_PER_GROUP: usize = GROUP / WINDOW;

/// One traced query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub query: u32,
    pub leftover: bool,
    pub terms: Vec<u16>,
    pub windows: Vec<u32>,
}

/// Parses a whole trace file. Returns (max_queries from the header, records).
pub fn parse(b: &[u8]) -> Result<(u32, Vec<Record>), String> {
    if b.len() < 16 || &b[..8] != MAGIC {
        return Err("not an HPTRACE1 file".into());
    }
    let u16_at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    if u32_at(8) != 1 {
        return Err(format!("trace version {} (want 1)", u32_at(8)));
    }
    let max_q = u32_at(12);
    let mut at = 16;
    let mut out = Vec::new();
    while at < b.len() {
        if at + 11 > b.len() {
            return Err(format!("truncated record header at byte {at}"));
        }
        let query = u32_at(at);
        let nt = usize::from(u16_at(at + 4));
        let nw = u32_at(at + 6) as usize;
        let leftover = b[at + 10] != 0;
        at += 11;
        if at + 2 * nt + 4 * nw > b.len() {
            return Err(format!("truncated record body for query {query}"));
        }
        let terms = (0..nt).map(|i| u16_at(at + 2 * i)).collect();
        at += 2 * nt;
        let windows: Vec<u32> = (0..nw).map(|i| u32_at(at + 4 * i)).collect();
        at += 4 * nw;
        if windows.windows(2).any(|p| p[0] >= p[1]) {
            return Err(format!("query {query}: windows not strictly increasing"));
        }
        out.push(Record {
            query,
            leftover,
            terms,
            windows,
        });
    }
    Ok((max_q, out))
}

/// Serialises records in the trace format (tests, tools).
pub fn write(max_q: u32, recs: &[Record]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(MAGIC);
    b.extend_from_slice(&1u32.to_le_bytes());
    b.extend_from_slice(&max_q.to_le_bytes());
    for r in recs {
        b.extend_from_slice(&r.query.to_le_bytes());
        b.extend_from_slice(&(r.terms.len() as u16).to_le_bytes());
        b.extend_from_slice(&(r.windows.len() as u32).to_le_bytes());
        b.push(r.leftover as u8);
        for t in &r.terms {
            b.extend_from_slice(&t.to_le_bytes());
        }
        for w in &r.windows {
            b.extend_from_slice(&w.to_le_bytes());
        }
    }
    b
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Policy {
    Window,
    Group,
    Adaptive,
}

impl Policy {
    pub const ALL: [Policy; 3] = [Policy::Window, Policy::Group, Policy::Adaptive];
    pub fn name(self) -> &'static str {
        match self {
            Policy::Window => "window",
            Policy::Group => "group",
            Policy::Adaptive => "adaptive",
        }
    }
}

/// A query prepared for replay: per term, the index of its encoded row (`None` = term
/// left out, e.g. not in the selected bin) and its synthetic weight.
pub struct Prepared {
    pub windows: Vec<u32>,
    /// (row index, weight) per replayed term, in search order.
    pub terms: Vec<(usize, u16)>,
}

impl Prepared {
    pub fn reads(&self) -> u64 {
        self.windows.len() as u64 * self.terms.len() as u64
    }
}

/// Builds the replay list for `recs`. `row_of(term)` gives the term's row index, or None
/// to skip the term (its weight slot is still consumed so weights don't depend on the
/// filter). Queries left with no terms are dropped.
pub fn prepare(recs: &[Record], mut row_of: impl FnMut(u16) -> Option<usize>) -> Vec<Prepared> {
    recs.iter()
        .filter_map(|r| {
            let terms: Vec<(usize, u16)> = r
                .terms
                .iter()
                .enumerate()
                .filter_map(|(j, &t)| row_of(t).map(|i| (i, 1 + (j % 7) as u16)))
                .collect();
            (!terms.is_empty()).then(|| Prepared {
                windows: r.windows.clone(),
                terms,
            })
        })
        .collect()
}

struct TermState {
    g: usize,
    pf: usize,
    filled: bool,
    buf: [u16; GROUP],
}

#[inline(always)]
fn consume(acc: &mut [u16; WINDOW], v: &[u16], w: u16) {
    for k in 0..WINDOW {
        acc[k] = acc[k].saturating_add(v[k].wrapping_mul(w));
    }
}

#[inline(always)]
fn fold(acc: &[u16; WINDOW]) -> u64 {
    acc.iter().map(|&x| u64::from(x)).sum()
}

/// Replays one query; returns its checksum. `states` is scratch (resized as needed).
#[inline]
pub fn replay_query<C: LabCodec, const POLICY: u8, const PREFETCH: bool>(
    codec: &C,
    rows: &[C::Row],
    q: &Prepared,
    states: &mut Vec<Box<TermStateOpaque>>,
) -> u64 {
    while states.len() < q.terms.len() {
        states.push(Box::new(TermStateOpaque(TermState {
            g: usize::MAX,
            pf: usize::MAX,
            filled: false,
            buf: [0; GROUP],
        })));
    }
    for s in states.iter_mut().take(q.terms.len()) {
        s.0.g = usize::MAX;
        s.0.pf = usize::MAX;
        s.0.filled = false;
    }
    let mut sum = 0u64;
    let mut win = [0u16; WINDOW];
    for (i, &w) in q.windows.iter().enumerate() {
        let w = w as usize;
        let g = w / WIN_PER_GROUP;
        let slot = w % WIN_PER_GROUP;
        let g2 = if PREFETCH {
            q.windows.get(i + 2).map(|&x| x as usize / WIN_PER_GROUP)
        } else {
            None
        };
        let mut acc = [0u16; WINDOW];
        for (j, &(ri, weight)) in q.terms.iter().enumerate() {
            let row = &rows[ri];
            let st = &mut states[j].0;
            if PREFETCH
                && let Some(g2) = g2
                && g2 != st.g
                && g2 != st.pf
                && g2 != g
            {
                codec.prefetch_group(row, g2);
                st.pf = g2;
            }
            match POLICY {
                0 => {
                    codec.decode_window(row, w, &mut win);
                    consume(&mut acc, &win, weight);
                }
                1 => {
                    if st.g != g {
                        codec.decode_group(row, g, &mut st.buf);
                        st.g = g;
                    }
                    consume(
                        &mut acc,
                        &st.buf[slot * WINDOW..(slot + 1) * WINDOW],
                        weight,
                    );
                }
                _ => {
                    if st.g != g {
                        st.g = g;
                        st.filled = false;
                        codec.decode_window(row, w, &mut win);
                        consume(&mut acc, &win, weight);
                    } else {
                        if !st.filled {
                            codec.decode_group(row, g, &mut st.buf);
                            st.filled = true;
                        }
                        consume(
                            &mut acc,
                            &st.buf[slot * WINDOW..(slot + 1) * WINDOW],
                            weight,
                        );
                    }
                }
            }
        }
        sum = sum.wrapping_add(fold(black_box(&acc)));
    }
    sum
}

/// Opaque per-term state (boxed so the 512-byte buffers don't move).
pub struct TermStateOpaque(TermState);

/// Replays every query; returns (checksum, per-query nanoseconds).
pub fn replay<C: LabCodec>(
    codec: &C,
    rows: &[C::Row],
    queries: &[Prepared],
    policy: Policy,
    prefetch: bool,
) -> (u64, Vec<u64>) {
    match (policy, prefetch) {
        (Policy::Window, false) => run::<C, 0, false>(codec, rows, queries),
        (Policy::Window, true) => run::<C, 0, true>(codec, rows, queries),
        (Policy::Group, false) => run::<C, 1, false>(codec, rows, queries),
        (Policy::Group, true) => run::<C, 1, true>(codec, rows, queries),
        (Policy::Adaptive, false) => run::<C, 2, false>(codec, rows, queries),
        (Policy::Adaptive, true) => run::<C, 2, true>(codec, rows, queries),
    }
}

fn run<C: LabCodec, const POLICY: u8, const PREFETCH: bool>(
    codec: &C,
    rows: &[C::Row],
    queries: &[Prepared],
) -> (u64, Vec<u64>) {
    let mut states = Vec::new();
    let mut sum = 0u64;
    let mut ns = Vec::with_capacity(queries.len());
    for q in queries {
        let t = std::time::Instant::now();
        let s = replay_query::<C, POLICY, PREFETCH>(codec, rows, q, &mut states);
        ns.push(t.elapsed().as_nanos() as u64);
        sum = sum.wrapping_add(s);
    }
    (black_box(sum), ns)
}

/// The checksum a correct replay must give, from the plain values (`values[row]` = the
/// row's block maxes as u8).
pub fn reference_checksum(values: &[&[u8]], queries: &[Prepared]) -> u64 {
    let mut sum = 0u64;
    for q in queries {
        for &w in &q.windows {
            let mut acc = [0u16; WINDOW];
            for &(ri, weight) in &q.terms {
                let src = values[ri];
                let mut v = [0u16; WINDOW];
                for (k, x) in v.iter_mut().enumerate() {
                    *x = src
                        .get(w as usize * WINDOW + k)
                        .map_or(0, |&b| u16::from(b));
                }
                consume(&mut acc, &v, weight);
            }
            sum = sum.wrapping_add(fold(&acc));
        }
    }
    sum
}

// ---------------------------------------------------------------------------------
// Access-pattern statistics (K1)
// ---------------------------------------------------------------------------------

/// Per-trace access statistics, per (query, term) read sequence.
#[derive(Clone, Debug)]
pub struct AccessStats {
    pub queries: u64,
    pub term_seqs: u64,
    pub reads: u64,
    /// Reads whose group equals the same term's previous read's group.
    pub same_group: u64,
    /// Reads whose window is the previous read's window + 1.
    pub adjacent: u64,
    /// Distinct groups touched, summed over (query, term).
    pub groups_touched: u64,
    /// Histogram of windows read per group touch (run of reads in one group), 1..=16.
    pub run_len: [u64; 17],
    /// Histogram of window strides (w_i - w_{i-1}) by power-of-two bucket: [1], [2,3], [4,7], ...
    pub stride_log2: [u64; 33],
    /// Windows per query (filter length), for percentiles.
    pub windows_per_query: Vec<u32>,
    /// Terms per query.
    pub terms_per_query: Vec<u16>,
}

impl Default for AccessStats {
    fn default() -> Self {
        AccessStats {
            queries: 0,
            term_seqs: 0,
            reads: 0,
            same_group: 0,
            adjacent: 0,
            groups_touched: 0,
            run_len: [0; 17],
            stride_log2: [0; 33],
            windows_per_query: Vec::new(),
            terms_per_query: Vec::new(),
        }
    }
}

impl AccessStats {
    pub fn of(recs: &[Record]) -> AccessStats {
        let mut s = AccessStats::default();
        for r in recs {
            s.queries += 1;
            s.windows_per_query.push(r.windows.len() as u32);
            s.terms_per_query.push(r.terms.len() as u16);
            let nt = r.terms.len() as u64;
            s.term_seqs += nt;
            s.reads += nt * r.windows.len() as u64;
            // The window sequence is the same for every term of the query.
            let mut prev: Option<usize> = None;
            let mut run = 0usize;
            let (mut same, mut adj, mut touched) = (0u64, 0u64, 0u64);
            let mut runs = [0u64; 17];
            let mut strides = [0u64; 33];
            for &w in &r.windows {
                let w = w as usize;
                match prev {
                    Some(p) if p / WIN_PER_GROUP == w / WIN_PER_GROUP => {
                        same += 1;
                        run += 1;
                    }
                    _ => {
                        if run > 0 {
                            runs[run] += 1;
                        }
                        touched += 1;
                        run = 1;
                    }
                }
                if let Some(p) = prev {
                    let d = w - p;
                    if d == 1 {
                        adj += 1;
                    }
                    strides[d.ilog2() as usize] += 1;
                }
                prev = Some(w);
            }
            if run > 0 {
                runs[run] += 1;
            }
            s.same_group += nt * same;
            s.adjacent += nt * adj;
            s.groups_touched += nt * touched;
            for (total, &x) in s.run_len.iter_mut().zip(&runs) {
                *total += nt * x;
            }
            for (total, &x) in s.stride_log2.iter_mut().zip(&strides) {
                *total += nt * x;
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_write_roundtrip_and_stats() {
        let recs = vec![
            Record {
                query: 0,
                leftover: false,
                terms: vec![3, 1],
                windows: vec![0, 1, 2, 17, 40],
            },
            Record {
                query: 5,
                leftover: true,
                terms: vec![2],
                windows: vec![16],
            },
        ];
        let b = write(9, &recs);
        assert_eq!(parse(&b).unwrap(), (9, recs.clone()));
        let s = AccessStats::of(&recs);
        assert_eq!(s.reads, 2 * 5 + 1);
        // query 0: groups 0,0,0,1,2 -> same-group reads 2 per term; runs 3,1,1
        assert_eq!(s.same_group, 4);
        assert_eq!(s.groups_touched, 2 * 3 + 1);
        assert_eq!(s.run_len[3], 2);
        assert_eq!(s.run_len[1], 2 * 2 + 1);
        assert_eq!(s.adjacent, 4);
        // strides 1,1,15,23 -> buckets 0,0,3,4
        assert_eq!(s.stride_log2[0], 4);
        assert_eq!(s.stride_log2[3], 2);
        assert_eq!(s.stride_log2[4], 2);
        // bad: unsorted windows
        let bad = write(
            1,
            &[Record {
                query: 0,
                leftover: false,
                terms: vec![1],
                windows: vec![3, 2],
            }],
        );
        assert!(parse(&bad).is_err());
    }
}
