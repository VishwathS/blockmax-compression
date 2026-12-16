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
| Dense/sparse hybrid T32/T56 + fdir | Sparse groups as pairs, dense groups bit-packed, fixed directory | 128/8: **2.644 GB, A +0.79 %, B -1.39 %** separate processes (C2, current 128/8 best, T56). 64/1: 6.939 GB (BS1_1) | 128/8, where most groups are occupied | At 64/1 only 18 % of document-level groups are occupied, but every group pays directory bytes (2.1 GB of 6.2 GB) | Parker's hybrid, tuned by us (loop) | understood |
| Hybrid + compact directory | T56 groups, directory only for occupied groups (bitmap + rank, or Elias-Fano) | 64/1: 4.524 GB (EF), 4.529 GB (bitmap) (BS1_2) | Cuts 34.8 % vs fdir at the same payload | Payload (3.08 GB on documents) now dominates; a hit needs 6+ lookups vs 2 | ours | understood (size), untested in search |
| Partitioned Elias-Fano (PEF), lab variant (simplified: cuts every 32 elements, partitions up to 1024, plain 13-byte partition headers) | Document positions in Elias-Fano partitions, one byte per value; superblock level stored as a second, independent PEF list | **Frozen bench (20261215-06): 32/1 3.345 GB, 64/1 3.152 GB, 128/1 3.002 GB**; block level 2.640 GB at every geometry (1.501 GB values + 1.139 GB positions and partition headers = 6.07 bits per posting for positions). 128/8: 1.612 GB (H3) | Sparse rows, any geometry | Values stay 8 bits (57 % of the block level); superblock positions are stored although they follow from the block level (362-704 MB); lab window decode ~8x slower than SIMDBP+window | paper (Ottaviano & Venturini 2014), simplified by us | reference format `pef`, KEEP; claim **provisional** (see Challenges 20261215-06) |
| Other posting codecs | OptPFD, Simple16, Simple8b, VarintG8IU, Elias-Fano | 128/8: OptPFD 1.587 GB, Simple16 1.675, EF 1.919, G8IU 2.396 (H3) | Size | 400-600 ns/window in the lab | Parker's list | measured at 128/8 only |
| Residuals vs superblock max | Store superblock max minus value, packed per superblock | 64/1: 3.141 GB (BS1_1 model), saves 10 MB vs PEF | Superblocks whose values are close to their max | Most occupied superblocks hold 1-4 postings, so the width byte per superblock eats the gain | Parker | needs a real format |
| High/low nibble split | Separate position lists per nonzero nibble | 64/1: 3.851 GB (BS1_1 model) | | Positions are paid twice | paper (Mackenzie et al. 2022) | measured (model), loses |
| Superblock high nibble | High 4 bits stored once at the superblock, low 4 bits per document, corrections where the high nibble differs | **64/1: 2.884 GB (BS1_1 model), smallest so far**, 70 % of postings need a correction | All geometries | Correction rate grows with superblock size (61 % at 32, 77 % at 128). **Caveat (found 2026-12-15 22:30):** the model's superblock level stores only high halves of maxima >= 16, not full maxima (examples/bs1.rs:379-388); with full maxima as in pef the predicted total is 3.114 GB at 64/1, only -38 MB vs pef | Parker | testing (20261215-07) |
| Superblock collapse | Drop a superblock's block maxes when its bound is "tight", use the superblock max | 128/8: -55 to -158 MB (SBC1) | | Tight superblocks are rare; bitmap costs more than mild rules save | Parker | dropped at 128/8 (small) |
| Relative quantization | Block max as a k-bit fraction of its superblock max (lossy bounds) | 128/8: k=5 -174 MB at A +3.7 %, C +4.2 % (RQ1) | | Fixed read cost (+1.9 % A, +4.0 % C) plus looser bounds steer the approximate search | ours (SBC2) | understood, not adopted; lossy, so outside the BS1 lossless phase |
| Per-term codec choice | Pick the cheapest codec per term | 128/8: 2.5 GB mix (H4) | | Tag and dispatch cost | Parker | untested at 64/1 |
| Alternating dense/sparse blocks | arXiv 2611.28555 | none | | | paper (Parker's pointer) | untested |
| LACONIC second model | 4-bit query quantization model | none | | needs another dataset | Parker | morning question |

## Current best per geometry (offline size, lossless)

| geometry | best layout | total bytes | vs SIMDBP | source | measured by frozen bench? |
|---|---|---:|---:|---|---|
| 128/8 | T56 + fdir | 2,644,480,130 | 0.216 x | C2 (also latency-confirmed) | no (hp-lab) |
| 64/1 | superblock high nibble | 2,884,345,778 | 0.077 x | BS1_1 size model | **no: model, and its superblock level lacks full maxima (not comparable; see catalogue)** |
| 32/1 | superblock high nibble | 2,922,388,242 | 0.075 x | BS1_1 size model | no |
| 128/1 | superblock high nibble | 2,858,876,625 | 0.078 x | BS1_1 size model | no |

Best MEASURED by the frozen bench (status: provisional). "vs SIMDBP" divides by a SIMDBP size MODEL (BS1_1);
SIMDBP has no measured row at block size 1 yet.

| geometry | layout | total bytes | vs SIMDBP (model) | results.tsv row |
|---|---|---:|---:|---|
| 32/1 | pef (lab PEF) | 3,344,599,022 | model not recorded here | 20261215-06 |
| 64/1 | pef (lab PEF) | 3,152,205,848 | 3.152 / 37.488 = 0.084 x | 20261215-06 |
| 128/1 | pef (lab PEF) | 3,002,384,276 | model not recorded here | 20261215-06 |

Size only, bp_spladev3 in BP order. Smallest in bytes says nothing about search cost: larger superblocks give looser
bounds. `pairs` (plain 5-byte pairs, sanity only) still has no row.

## Open questions (ranked)

1. A measured SIMDBP row at 32/1, 64/1, 128/1 in the frozen bench (a `simdbp` format behind the interface, reusing
   the crate's byte-identical encoder). Every "vs SIMDBP" number is a model until then (objection 2 of 20261215-06).
   The BS1_1 PEF model is answered: real bytes = model + 8 B per term per level.
2. Superblock high nibble as a real format (task 20261215-07, full superblock maxima): predicted 3.239 / 3.114 /
   3.021 GB at 32/64/128, i.e. -105 / -38 / +18 MB vs pef. If it holds, the 2.884 GB model "best" was mostly the
   missing low halves of superblock maxima. Follow-up: can the correction stream be cheaper (a default high half
   chosen per superblock to minimise corrections, instead of the maximum's)?
3. Can the superblock level be derived from the block level positions instead of stored separately? Upper bound on
   the gain: the superblock positions inside pef's 362-704 MB superblock level. A fair reference for this family is
   pef with superblock maxima only (positions derived), not pef as is.
4. Per-term choice between PEF and a group layout: where is the crossover by list length?
5. Values: bit-pack values per partition at the partition's max width instead of one byte each.
6. Alternating dense/sparse preprint: read and map onto the interface.
7. Which of these layouts are cheap to read? Blocked until the access simulator exists (supervised).
8. (Morning question) program.md asks for reference rows for both `pairs` and `pef`, but each job runs one format
   and the turn prompt asks for a new format per task. Default applied: run `pef` (the real reference) as task 06
   with no new code, and skip the `pairs` row tonight (it is a sanity format, about 5 bytes per posting, never a
   candidate). Run it later if you want the row.

## Backburner

- LACONIC model (needs data). Lossy bounds (RQ1 family) at block size 1. Superblock collapse at block size 1.

## Session log

- 2026-12-15: notebook seeded; frozen benchmark `bs1_bench` and reference formats `pairs`, `pef` added.
- 2026-12-15 22:19 task 20261215-06: reference run of `pef` at 32/1, 64/1, 128/1 (program.md's first task; results.tsv
  empty, so nothing new can be compared yet). Rejected for now: superblock high nibble as a real format (next task, needs a baseline row first) and the `pairs` row (sanity only; see open question 8).
- 2026-12-15 22:30 result 20261215-06, KEEP, claim provisional: pef measured 3.345 / 3.152 / 3.002 GB at 32/64/128,
  each 458,208 B (2 levels x 28,638 terms x 8 B) above the model, as predicted; all terms round-trip; 128.6 s.
  Mechanism: the block level (2.640 GB) has one entry per posting, so it does not depend on S; only the superblock
  level shrinks (704 -> 512 -> 362 MB), by about 0.72x per doubling rather than 0.5x, because many occupied
  superblocks hold one or two postings and do not merge when S doubles.
  Eight questions: (1) size only. (2) vs SIMDBP 64/1 0.084 x, but SIMDBP is a BS1_1 model; vs current model best
  (superblock high nibble, 2.884 GB) pef is 268 MB larger. (3) pef bytes measured; SIMDBP and high-nibble numbers are
  models. (4) size does not depend on k, beta, mu, gamma; it depends on geometry (superblock level only), dataset and
  BP order (untested shuffled). (5) unknown; a value read is binary search over partitions, select in EF, then a
  value lookup, a chain of dependent loads. (6) lossless over nonzero postings. (7) paper (Ottaviano & Venturini
  2014), our simplified version. (8) the model match is by construction (same code), so it checks serialization,
  not the model; no sign of a bug (posting count 1,500,950,638 matches, every term round-trips from fresh bytes).
  Challenges 20261215-06:
  1. downgraded: the claim becomes "serialization = size model + 8 B per term per level (exactly 229,104 B per level
     at every geometry)"; this is not an independent validation of the PEF model (same code, examples/bs1.rs:154 and
     src/lab/pef.rs).
  2. downgraded: 0.084 x divides a measured number by a modelled SIMDBP number; recorded as "vs SIMDBP (model)".
     Fix: measured SIMDBP row (open question 1). Against the inverted-index reference (~1.5-2 GB, unverified) pef at
     64/1 is 1.2-1.7 GB larger; its block level alone is 0.6-1.1 GB above it.
  3. downgraded: labelled "lab PEF (simplified)"; positions plus partition headers cost
     (2,640,424,361 - 1,500,950,638) x 8 / 1,500,950,638 = 6.07 bits per posting. Not compared with published PEF
     or PISA yet, so "beats pef" in later rows means "beats our lab PEF".
  4. downgraded: 128/1 is smallest in bytes only, no search-cost claim. The superblock positions are redundant by
     construction; family-7 gains must be measured against a pef variant with maxima only (open question 3).
  5. downgraded: only pef has reference rows; `pairs` was skipped by a written default (open question 8), and SIMDBP
     has no measured row. Later rankings stay provisional until the SIMDBP row exists.
  6. downgraded: "lossless over nonzero postings" (bs1_bench.rs:145 drops impact 0). For block maxes a zero is the
     same as no posting, so nothing a search reads is lost, but the count of zero-impact CIFF postings is not
     reported. The three optional edge-case tests were not added (no code change on f2c9793).
  7. downgraded: specific to bp_spladev3 in BP order; no shuffled-order CIFF exists; no speed claim made.
  8. answered: the term-dictionary exclusion is uniform for every format by the frozen bench (bs1_bench.rs:4-5,
     program.md:44-45); for pef it is about 0.46 MB. Formats within ~1 MB of each other will be called a tie.
- 2026-12-15 22:30 task 20261215-07: `sb_high_nibble` (Parker's high-half-at-superblock idea, family 3) as a real
  format with FULL superblock maxima, all three geometries; follows the 22:19 log's stated next task (no step back
  yet). Reading the BS1_1 model showed its 2.884 GB omitted the low halves of superblock maxima, so the honest
  prediction is 3.114 GB at 64/1 (-38 MB vs pef) and a loss at 128/1. Rejected for now: a measured `simdbp` row
  (open question 1; next task 08, the model uses the crate's exact SIMDBP byte functions so little uncertainty),
  derived superblock positions (family 7) and per-partition value packing (both after this, to keep one change).
