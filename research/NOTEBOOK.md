# Research notebook

Kept by the planner. Short enough to read in five minutes. Seeded 2026-12-15 from `~/lsp-work/checkpoints/`.

## Goal and constraints

Find which representations of both block-max levels save space at block size 1 (64/1 first), and why, within a
latency budget of about +10 % at configs A and C. Overnight work is offline: exact bytes and a lossless round trip
on all terms, from the frozen benchmark. `decode_proxy_ns` is NA until a query-driven access simulator exists,
so comparisons are **size and correctness only**. Details: `program.md`.

## Method catalogue

Abbreviations used below: "fdir" = a fixed directory of 100 bytes per 32 groups of 256 documents. "T56" = store a
256-document group as (position, value) byte pairs if it has 56 or fewer nonzeros, otherwise bit-pack it at the
width of its largest value.

| family | plain description | best measured result | wins where | loses where, why | idea from | status |
|---|---|---|---|---|---|---|
| SIMDBP | Parker's format: bit-pack every 256-value group at its max width | 128/8: 12.215 GB. 64/1: 37.488 GB (BS1_1, model) | Fast in his search | At block size 1 most groups hold a few nonzeros among 256 slots, so it stores mostly zeros | Parker | baseline |
| Dense/sparse hybrid T32/T56 + fdir | Sparse groups as pairs, dense groups bit-packed, fixed directory | 128/8: **2.644 GB, A +0.79 %, B -1.39 %** separate processes (C2, current 128/8 best, T56). 64/1: 6.939 GB (BS1_1) | 128/8, where most groups are occupied | At 64/1 only 18 % of document-level groups are occupied, but every group pays directory bytes (2.1 GB of 6.2 GB) | Parker's hybrid, tuned by us (loop) | understood at 128/8; 64/1 provisional (model) |
| Hybrid + compact directory | T56 groups, directory only for occupied groups (bitmap + rank, or Elias-Fano) | 64/1: 4.524 GB (EF), 4.529 GB (bitmap) (BS1_2) | Cuts 34.8 % vs fdir at the same payload | Payload (3.08 GB on documents) now dominates; a hit needs 6+ lookups vs 2 | ours | provisional (size model, not frozen bench), untested in search |
| Partitioned Elias-Fano (PEF) | Positions in Elias-Fano partitions, one byte per value | 128/8: 1.612 GB (H3, slow in lab: 90 ns/window). 64/1: 3.152 GB (BS1_1 model) | Sparse rows, any geometry | Values stay 8 bits; lab window decode ~8x slower than SIMDBP+window | paper (Ottaviano & Venturini 2014) | reference format `pef` in the bench |
| Other posting codecs | OptPFD, Simple16, Simple8b, VarintG8IU, Elias-Fano | 128/8: OptPFD 1.587 GB, Simple16 1.675, EF 1.919, G8IU 2.396 (H3) | Size | 400-600 ns/window in the lab | Parker's list | measured at 128/8 only |
| Residuals vs superblock max | Store superblock max minus value, packed per superblock | 64/1: 3.141 GB (BS1_1 model), saves 10 MB vs PEF | Superblocks whose values are close to their max | Most occupied superblocks hold 1-4 postings, so the width byte per superblock eats the gain | Parker | needs a real format |
| High/low nibble split | Separate position lists per nonzero nibble | 64/1: 3.851 GB (BS1_1 model) | | Positions are paid twice | paper (Mackenzie et al. 2022) | measured (model), loses |
| Superblock high nibble | High 4 bits stored once at the superblock, low 4 bits per document, corrections where the high nibble differs | **64/1: 2.884 GB (BS1_1 model), smallest so far (provisional)**, 70 % of postings need a correction | All geometries | Correction rate grows with superblock size (61 % at 32, 77 % at 128) | Parker | needs a real format |
| Superblock collapse | Drop a superblock's block maxes when its bound is "tight", use the superblock max | 128/8: -55 to -158 MB (SBC1) | | Tight superblocks are rare; bitmap costs more than mild rules save | Parker | dropped at 128/8 (small) |
| Relative quantization | Block max as a k-bit fraction of its superblock max (lossy bounds) | 128/8: k=5 -174 MB at A +3.7 %, C +4.2 % (RQ1) | | Fixed read cost (+1.9 % A, +4.0 % C) plus looser bounds steer the approximate search | ours (SBC2) | understood, not adopted; lossy, so outside the BS1 lossless phase |
| Per-term codec choice | Pick the cheapest codec per term | 128/8: 2.5 GB mix (H4) | | Tag and dispatch cost | Parker | untested at 64/1 |
| Alternating dense/sparse blocks | arXiv 2611.28555 | none | | | paper (Parker's pointer) | untested |
| LACONIC second model | 4-bit query quantization model | none | | needs another dataset | Parker | morning question |

## Current best per geometry (offline size, lossless)

| geometry | best layout | total bytes | vs SIMDBP | source | measured by frozen bench? |
|---|---|---:|---:|---|---|
| 128/8 | T56 + fdir | 2,644,480,130 | 0.216 x | C2 (also latency-confirmed) | no (hp-lab) |
| 64/1 | superblock high nibble | 2,884,345,778 | 0.077 x | BS1_1 size model | **no: model, needs a real format** |
| 32/1 | superblock high nibble | 2,922,388,242 | 0.075 x | BS1_1 size model | no |
| 128/1 | superblock high nibble | 2,858,876,625 | 0.078 x | BS1_1 size model | no |

Bench reference formats (on explore/bs1): `pairs` (plain 5-byte pairs, sanity only, never compared with SIMDBP or
the model rows) and `pef`. Their full-data rows are not in results.tsv yet (still true after dry run 20261215-05,
which timed out on purpose and wrote no rows). Status of `pairs`: provisional, no measured full-data row.

## Open questions (ranked)

1. Do the BS1_1 size models hold as real formats in the frozen bench? First record a `pairs` row at 64/1 as the
   baseline any later byte-for-byte check needs (hand check on smoke: total = sum over levels of 4 + 5 x nnz, plus
   headers, taken from the serialized buffer length). Then `pef` at 32/64/128 (prediction:
   within 0.5 % of 3.344 / 3.152 / 3.002 GB; the serialized row header is 12 bytes instead of 4).
   Orchestrator still unproven on the leg benchmark -> summary.json -> results.tsv row; a dry run that finishes
   inside its limit must show it before a real result relies on it.
2. Superblock high nibble as a real format: does 2.884 GB hold, and can the correction stream be cheaper
   (for example, corrections only where the high nibble is lower than the parent's)?
3. Can the superblock level be derived from the block level positions instead of stored separately?
4. Per-term choice between PEF and a group layout: where is the crossover by list length?
5. Values: bit-pack values per partition at the partition's max width instead of one byte each.
6. Alternating dense/sparse preprint: read and map onto the interface.
7. Which of these layouts are cheap to read? Blocked until the access simulator exists (supervised).

MORNING QUESTION (step back 2026-12-15): should program.md say that the first real night starts with reference
rows (`pef` at 64/1, then `pairs`) before any new format, so every later number has a frozen-bench anchor?
Default applied until answered: yes, in that order, program.md itself unchanged. Second question: parker_emails.md
holds only the template, so his wording cannot be checked; please paste the emails. Default: use program.md.

## Step back 2026-12-15 (budget nearly used up: dry run complete)

- Learned: nothing about compression. The only task (20261215-05, dry run) showed that the orchestrator's timeout
  and process-group stop work; it wrote no results rows. results.tsv is still empty, so every size in this notebook
  (for example the superblock high nibble at 2.884 GB, 0.077 x SIMDBP's 37.488 GB at 64/1) is a BS1_1 size model,
  not a frozen-bench measurement. The leg benchmark -> summary.json -> results.tsv row is unproven.
- Drifting? No, too early: no family has had even one frozen-bench test. Untested as real formats: all eight
  families. Never tested at all, even as a model: alternating dense/sparse blocks (arXiv 2611.28555), position
  sharing between levels (family 7), per-term codec choice at 64/1, bit-packed values per partition, LACONIC.
- Biggest unknown: whether the model sizes survive as real stored bytes with a full round trip (the models
  round-tripped 63 sampled terms). Every ranking depends on it. Not yet worked on; the dry run could not reach it.
- Parker would say: "So what did you learn?" He would ask whether the 2.9 GB figures are real bytes, how they
  compare with his SIMDBP and with his own ~5.5-6 GB estimate, and why the dense/sparse preprint is still unread.
- program.md: one proposed change (reference rows first), written as a morning question above.
- Claims downgraded to provisional: the catalogue statuses "understood" for the hybrid and compact-directory rows
  and "smallest so far" for the superblock high nibble rest on size models nobody has challenged.
- Next tasks: (1) `pef` at 64/1 in the frozen bench, prediction 3.152 GB within 0.5 %, which also proves the
  results leg; (2) superblock high nibble as a real format, the smallest model and Parker's idea; (3) a reading
  task mapping the dense/sparse preprint onto `Bs1Format`, the one family with no number at all (breadth).

## Backburner

- LACONIC model (needs data). Lossy bounds (RQ1 family) at block size 1. Superblock collapse at block size 1.

## Session log

- 2026-12-15: notebook seeded; frozen benchmark `bs1_bench` and reference formats `pairs`, `pef` added.
- 2026-12-15 21:16 (dry run): task 20261215-05 is a comment-only edit to `pairs` to test the orchestrator.
  Rejected: any real experiment (dry run cycle only checks the plumbing, not research).
- 2026-12-15 21:22 (dry run): 20261215-05 DROP. Gate passed; the job hit the deliberate 240 s sleep and was stopped
  at 181 s, so no rows. Learned: timeout and process-group stop work; the results leg is untested. Claim provisional.
  Prediction (identical to the prior `pairs` row) could not be checked: no prior row exists and none was produced.
  Mechanism: the test-aid sleep exceeds the 180 s limit by design, not a format fault.
  Eight questions: (1) neither size nor speed, no measurement; (2) nothing to compare, no SIMDBP or prior row;
  (3) nothing measured except gate PASS and timeout (orchestrator); (4) no; (5) not applicable; (6) `pairs` is
  lossless by design, unverified on full data here; (7) no idea tested, plumbing check; (8) simplest explanation
  of the timeout is the declared sleep, confirmed by the job log line "--sleep-secs 240 (test aid)".
  Challenges 20261215-05:
  1. downgraded: the prediction was untestable (results.tsv has only its header; NOTEBOOK says no `pairs` row);
     planner fault. Claim becomes "no comparison made". Fix queued as open question 1.
  2. downgraded: this run tested only the timeout/stop path and report copying (job log has one line, no rows).
     Claim becomes "timeout path works", not "end to end works".
  3. downgraded: byte accounting of `pairs` is not checked by this run; stays unverified until a smoke hand check
     (open question 1).
  4. downgraded: gate PASS is the orchestrator's fact; the 200/0/1 total is the coder's summary, and no full-data
     round trip was run. No round-trip claim is made.
  5. answered: no `pairs` number was produced or placed next to the model rows; NOTEBOOK "Current best" is
     unchanged and `pairs` is labelled sanity only.
- 2026-12-15 21:23 (dry run end): morning report written. One task, one usage-limit wait (60 s), no disk or load
  events. Results leg untested, so the next session opens with `pef` at 64/1 as the anchor.
