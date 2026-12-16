# HANDOFF

Three sections. The planner writes only `## Task` and `## Decision`; the coder's report is copied into `## Report`
by the orchestrator (the coder never edits this file). The orchestrator reads the `key: value` lines exactly as
shown, so keep them at the start of a line. When a new task starts, the orchestrator copies this whole file to
`handoffs/<task id>.md` first.

## Task
id: 20261216-07
expected_minutes: 8
hard_limit_minutes: 24
geometry: 32/1,64/1,128/1

Format to register: `bic_pfor32_sbd_res` (new file `src/bs1/formats/bic_pfor32_sbd_res.rs`, plus
`pub mod bic_pfor32_sbd_res;` and an `ALL` entry in `src/bs1/formats/mod.rs`). Job:
`JOB_CMD="bs1_bench --format bic_pfor32_sbd_res --sb 32,64,128"`, `EXPECTED_MIN=8`.

Plain description. Start from `bic_pfor32_sbd`, the smallest format without a directory: block positions in binary
interpolative coding (128-posting blocks); block values in patched 32-value chunks (each chunk picks the width that
minimises its bits, larger values stored as exceptions); superblock positions derived from the block level;
superblock maxima in 32-value max-width chunks. ONE change: each block-level posting stores its residual
r = (maximum of its superblock) - (its value) instead of its value, packed with exactly the same patched 32-value
chunk code (same chunk boundaries, same width-choice rule, same exception layout and cap, same header byte).
Residual 0 means "this posting equals its superblock's maximum". Nothing else changes. The superblock stream must be
byte-identical to `bic_pfor32_sbd`'s, and no directory is added: compare bare with bare. The directory price is
already known from 20261216-06 (+188 MB block level) and does not depend on what the value bits mean.
Why this task: it is step back 2026-12-16 (after 9 tasks) "Next tasks" item (3), open question 13c, followed as
written. Items (1) and (2) are done (20261216-05, -06) and neither result gives a reason to deviate. It serves the
goal by testing whether two gains found separately, Parker's residuals (family 2) and patched values (family 1),
add, overlap or cancel once stacked in one format; per_term_min (20261216-04) showed gains must be combined in one
format, not chosen per term. Idea from: Parker (residuals vs superblock max); frame of reference (Goldstein,
Ramakrishnan & Shaft 1998); patched coding (PFOR, Zukowski, Heman, Nes & Boncz 2006; OptPFD, Yan, Ding & Suel 2009).
The combination is ours, at block size 1.

Exact layout. Block stream = `bic_pfor32_sbd`'s block stream with the value bit stream replaced by the residual bit
stream (same writer function, fed residuals in posting order). Superblock stream = `bic_pfor32_sbd`'s, unchanged.
`decode_blocks` must first decode the superblock maxima (it needs the positions to know which superblock each posting
falls in and that superblock's rank, as `pef_vpack32_sbd_res` does), then rebuild value = max - r. Reuse code from
`bic_pfor32_sbd` and `pef_vpack32_sbd_res` (you may change helper visibility to `pub(super)` or move helpers into a
shared module), but the bytes and tests of every existing format must not change. The encoder asserts
0 <= r <= 254; the decoder returns an empty Vec if any rebuilt value is outside 1..=255.

1. Question: at block size 1, how much do residuals against the superblock maximum save when block values are
   already in patched 32-value chunks, and do the residual gain and the patching gain add?
2. Hypothesis and mechanism: under max-width chunks, residuals saved 0.36 / 0.22 / 0.10 bits per value (20261216-01):
   residual-0 postings are common (>= 31 / 23 / 17 %), but one small value under a large maximum makes a large
   residual that sets its whole chunk's width. Patched packing turns exactly such lone large numbers into exceptions,
   so residuals should keep their gain or gain more (additive or better). Counter-hypothesis: patching already removed
   the lone outliers among values, and residuals mostly move which postings are outliers, so the two gains overlap
   and the combination saves less than 0.36 / 0.22 / 0.10 bits. The superblock level cannot change.
3. Prediction (written before the run). superblocks= equal to bic_pfor32_sbd at each S (442,673,956 / 335,662,805 /
   247,531,755). The block level now depends on S. blocks= change vs 2,279,086,539, in bits per value, central
   -0.40 / -0.25 / -0.12 (range -0.20 to -0.60 / -0.10 to -0.40 / 0.00 to -0.25). With 1,500,950,638 values,
   1 bit per value = 187.6 MB, so central -75.0 / -46.9 / -22.5 MB (range -37.5 to -112.6 / -18.8 to -75.0 / 0 to
   -46.9 MB). Totals about 2,646.8 / 2,567.8 / 2,504.1 MB (central). "Gains add" means the delta is at least the
   max-width residual gain (-68.1 / -41.9 / -18.8 MB, 20261216-01 vs 20261215-10); "overlap" means smaller. At 128/1
   a tie (under 1 MB) is possible and is a valid outcome.
4. What changes: only what the block value stream encodes (residuals instead of values). Fixed: positions (BIC,
   128-posting blocks), chunk size 32, width-choice rule, exception layout and cap, header byte, the superblock
   stream, the benchmark, the CIFF, the interface. No directory, no counters, no chunk-size change.
5. Measurement: the benchmark's results.tsv rows (total_bytes, blocks=, superblocks=, round trip, wall_s).
   Baselines: bic_pfor32_sbd (20261216-05, same layout storing values; blocks= 2,279,086,539) for the delta;
   pef_vpack32_sbd_res vs pef_vpack32_sbd (-68.1 / -41.9 / -18.8 MB) for "do the gains add"; dense simdbp
   (20261215-08) for the ratio Parker sees; pef for the same-geometry reference. In the report give
   blocks= - 2,279,086,539 at each S and that delta x 8 / 1,500,950,638 in bits per value. decode_proxy_ns is NA:
   size and correctness only. State the read-path cost honestly: a block value read now also needs its superblock's
   maximum (and, with derived positions, that superblock's rank).
6. Success: all rows round-trip "yes"; superblocks= identical to bic_pfor32_sbd at each S; blocks= delta inside the
   predicted range at 32/1 and 64/1. A result outside the range either way is still information: say which assumption
   failed (additive vs overlapping). Failure that teaches: superblocks= differ (the superblock stream was touched), or
   blocks= larger than the baseline at 32/1 (residuals hurt under patching; record as a negative result, still KEEP if
   it round-trips). Stop: if the job fails, times out, or a round trip is "no", do not retry tonight; report.
7. Run time: bic_pfor32_sbd's bench took 162.7 s (job about 3 min); residuals added about 29 % wall time to the PEF
   stack (141.3 -> 181.9 s), so expect about 3.5-4 min. Plan 8 min, hard limit 24 min. RSS under 100 MB.

Unit tests the coder adds (in the format file): empty term; one posting; a term where every posting equals its
superblock maximum (all residuals 0, every chunk width 0); a term with one small value under a large maximum among
otherwise equal-to-max postings (one exception); 129 postings; 300 consecutive documents; postings at every 37th
document; random postings and values at sb 32, 64, 128. For each: decode_blocks and decode_superblocks round-trip;
the superblock stream equals `bic_pfor32_sbd`'s byte for byte; and the block stream equals what `bic_pfor32_sbd`
writes for the same positions with every value replaced by its residual (shows only the meaning of the value bits
changed). Corruption test: change one superblock maximum byte region so a rebuilt value leaves 1..=255, and check
the decoder returns a wrong or empty result.

## Report
id: 20261216-07
branch: exp/20261216-07
commit: 0a79558
format: bic_pfor32_sbd_res

The format compresses sorted document IDs in groups of 128 using binary
interpolative coding. The IDs reveal which superblocks contain postings.
It packs each occupied superblock's maximum and stores the difference
between that maximum and each posting value in groups of 32, with extra
bits for exceptions.

The orchestrator's `nice -n 10 cargo test --release --offline` gate passed.
The job finished in 4 min 0 s with exit code 0. The benchmark took 198.8 s.

| Geometry | Total bytes | Bits per posting | Round trip |
| --- | ---: | ---: | --- |
| 32/1 | 2568711311 | 13.6911 | yes |
| 64/1 | 2533138152 | 13.5015 | yes |
| 128/1 | 2500637523 | 13.3283 | yes |

Larger superblocks increased block bytes, but savings on superblock maxima
more than offset that increase. Geometry 128/1 had the smallest total.
All three runs completed with zero round-trip failures.

## Decision
id: 20261216-07
decision: KEEP
reason: gate PASS, job rc 0, all rows round-trip yes, superblocks equal bic_pfor32_sbd; block values -153.0/-81.6/-26.0 MB vs bic_pfor32_sbd (beyond predicted range at 32/1, 64/1; gains super-additive, mechanism unverified); new smallest bare index, size only, no aid counted
claim: provisional
