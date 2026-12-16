# HANDOFF

Three sections. The planner writes only `## Task` and `## Decision`; the coder's report is copied into `## Report`
by the orchestrator (the coder never edits this file). The orchestrator reads the `key: value` lines exactly as
shown, so keep them at the start of a line. When a new task starts, the orchestrator copies this whole file to
`handoffs/<task id>.md` first.

## Task
id: 20261216-04
expected_minutes: 20
hard_limit_minutes: 60
geometry: 32/1,64/1,128/1

Format to register: `per_term_min` (new file `src/bs1/formats/per_term_min.rs`, plus `pub mod per_term_min;` and an
`ALL` entry in `src/bs1/formats/mod.rs`). Job: `JOB_CMD="bs1_bench --format per_term_min --sb 32,64,128"`,
`EXPECTED_MIN=20`.

Plain description. For every term, encode it with each of eight formats we already kept, and store whichever gives
the fewest total bytes (blocks + superblocks) for that term, plus a one-byte tag saying which one was used. Nothing
new is coded: the eight formats are called through the `Bs1Format` trait exactly as they are. Method family 5
(per-list codec choice, Parker's idea): step back 2026-12-16 "Next tasks" item (3), followed as written; items (1)
and (2) ran as 20261216-02 and -03, and neither result gives a reason to deviate (BIC and residuals improve different
parts of the block level, so whether terms disagree about the best format is exactly the open question).

Candidate list, FIXED order (the tag is the index; do not derive it from `ALL`, so later registry changes cannot
change these bytes):
  0 `bic_vpack32_sbd`, 1 `pef_vpack32_sbd_res`, 2 `pef_vpack32_sbd`, 3 `pef_vpack32`, 4 `pef`,
  5 `sb_high_nibble`, 6 `t56_bitmap`, 7 `simdbp`.
(`pairs` is excluded: sanity format, never smaller.) Use the unit structs from the existing format modules; do not
copy or change any of their code.

Layout:
- `encode`: for each candidate i in order, e_i = candidate.encode(docs, sb, postings); pick the i with the smallest
  e_i.total_bytes(), ties going to the LOWER index. Output `blocks` = [i as u8] followed by e_i.blocks;
  `superblocks` = e_i.superblocks unchanged. The tag byte is counted (it sits in `blocks`).
- `decode_blocks` / `decode_superblocks`: read the tag from blocks[0], build an `Encoded` whose blocks are
  blocks[1..] and whose superblocks are the stored superblocks, and call that candidate's decode. Unknown tag or
  empty blocks: panic with a clear message (the benchmark counts that as a failure).

1. Question: do terms disagree about which of our kept formats is smallest, and how many bytes does choosing per
   term save against the single best format (bic_vpack32_sbd) at 32/1, 64/1 and 128/1?
2. Hypothesis and mechanism: the kept formats differ in two places. Positions: BIC (5.04 bits average) against lab
   PEF (6.07). Values: residuals against the superblock maximum (pef_vpack32_sbd_res) save 0.36 / 0.22 / 0.10 bits
   per value on average, against plain values. BIC's average edge (about 1 bit) is about 3 to 10 times the residual
   edge, so most terms should pick bic_vpack32_sbd. A term picks the residual format only when its postings are
   badly clustered (BIC close to PEF) and its values sit close to their superblock maximum (many residuals of 0 in
   whole chunks). Dense layouts (t56_bitmap, simdbp) should almost never win: even the densest term pays about
   8 bits per document in dense SIMDBP against about 8 bits per POSTING in BIC plus packed values, and no term is in
   every document. Very short lists might go to whichever format has the smallest fixed header (BIC: u32 count plus
   two varints; PEF: 8-byte row header plus a 13-byte partition header), which also favours BIC.
3. Prediction (written before the run). Hard bound (a check, not a guess): at every geometry
   total <= bic_vpack32_sbd total + 28,638 B (one tag per term), that is <= 2,768,815,016 / 2,661,803,865 /
   2,573,672,815 B. If this fails, the choice or the accounting is broken.
   Central: savings vs bic_vpack32_sbd of -20 / -10 / -5 MB at 32 / 64 / 128 (range -1 to -80 MB), so about
   2,749 / 2,652 / 2,569 MB; vs dense SIMDBP (measured 39.190 / 37.488 / 36.440 GB) still about 0.070 x. The saving
   shrinks with S because the residual edge shrinks with S (20261216-01). Superblocks= will be within a few MB of
   bic_vpack32_sbd's (442,673,956 / 335,662,805 / 247,531,755 B): equal for every term that picks tag 0, 1 or 2
   (same superblock bytes), larger only for terms that pick 3-7. blocks= is no longer identical across S (the choice
   can depend on S); a difference under about 30 MB between geometries is expected.
4. What changes: only the selection per term among existing formats, plus one tag byte per term. Fixed: every
   candidate's code and bytes, the benchmark, the CIFF, the interface. Do not add new candidates, combine features
   (for example BIC positions with residual values), or choose separately per level in this task.
5. Measurement: the benchmark's results.tsv rows (total_bytes, blocks=, superblocks=, bits_per_posting, round trip,
   wall_s). Saving = total - bic_vpack32_sbd total (20261216-03: 2,768,786,378 / 2,661,775,227 / 2,573,644,177 B).
   Baselines: bic_vpack32_sbd (current smallest), pef_vpack32_sbd_res (20261216-01), dense simdbp (20261215-08, the
   ratio for Parker). How many terms pick each tag is NOT reported by the frozen bench; do not read the CIFF in a test
   to get it. In the report write "choice counts: not available". decode_proxy_ns is NA: size and correctness only.
6. Success: all rows round-trip "yes" and the hard bound in 3 holds. Useful whatever it shows: a saving under about
   1 % (about 27 MB) means our formats' gains are uniform across terms, so per-term choice among them is not worth
   a dispatch, and the next step is to combine features (BIC positions with residual values) instead of choosing; a
   saving above about 3 % means terms really differ and per-term choice deserves a version with choice counts and a
   per-level choice. Failure that teaches: the hard bound fails (accounting or tie rule wrong). Stop: if the job
   fails, times out, or a round trip is "no", do not retry tonight; report.
7. Run time: the job encodes every term eight times per geometry. Single-format wall times were pef 128.6 s, simdbp
   273.8 s, pef_vpack32 129.6 s, pef_vpack32_sbd 141.3 s, pef_vpack32_sbd_res 181.9 s, t56_bitmap 95.7 s,
   bic_vpack32_sbd 153.2 s, sb_high_nibble about 130 s (sum about 1,234 s), each including one decode pass; encode
   is perhaps half of that, plus one decode per term here: about 10-12 min. Plan 20 min, hard limit 60 min. Memory:
   simdbp builds one dense row per term (8.84 M values), about 20-40 MB; keep RSS under 200 MB by dropping the
   losing encodings as soon as each candidate is compared (keep only the current best).

Unit tests the coder adds (in the format file): empty term (whatever the candidates do, round trip and tag present);
one posting; a run of 300 consecutive documents; postings at every 37th document; random postings at sb 32, 64, 128;
for each of these, the chosen bytes after the tag equal the chosen candidate's own encoding byte for byte, and the
total equals 1 + the minimum of the eight candidates' totals; a tie case (two candidates equal) picks the lower tag
if one can be built cheaply, otherwise test the tie rule on a hand-made helper; an unknown tag (for example 200)
panics in decode.

## Report
id: 20261216-04
branch: exp/20261216-04
commit: 8c37446
format: per_term_min

For each term, the encoder tries eight formats and keeps the one with the smallest combined block and superblock size. It stores both streams and prefixes the block stream with one byte identifying the format. The first candidate wins ties.

The release test gate (`nice -n 10 cargo test --release --offline`) passed. All four format tests passed, covering minimum size and round trips, ties, missing tags, and unknown tags.

The job finished with exit code 0 after 12 min 0 s. The benchmark measured 677.2 s for 28,638 terms on bp_spladev3.

| Geometry | Total bytes | Bits per posting | Round trip |
|---|---:|---:|---|
| 32/1 | 2768291900 | 14.7549 | yes |
| 64/1 | 2661626342 | 14.1863 | yes |
| 128/1 | 2573613928 | 13.7172 | yes |

From 32/1 to 128/1, block storage grew by 464,229 bytes while superblock storage shrank by 195,142,201 bytes. All geometries completed with zero round-trip failures. No work remains for this run.

## Decision
id: 20261216-03
decision: KEEP
reason: gate PASS, job rc 0, all rows round-trip yes, superblocks equal pef_vpack32_sbd to the byte; positions 5.04 vs 6.07 bits (lab PEF), new smallest at every geometry, size only, no directory counted
claim: provisional
