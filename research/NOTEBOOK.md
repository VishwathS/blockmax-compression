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
| Dense/sparse hybrid T32/T56 + fdir | Sparse groups as pairs, dense groups bit-packed, fixed directory | 128/8: **2.644 GB, A +0.79 %, B -1.39 %** separate processes (C2, current 128/8 best, T56). 64/1: 6.939 GB (BS1_1) | 128/8, where most groups are occupied | At 64/1 only 18 % of document-level groups are occupied, but every group pays directory bytes (2.1 GB of 6.2 GB) | Parker's hybrid, tuned by us (loop) | understood at 128/8; 64/1 number provisional (model) |
| Hybrid + compact directory | T56 groups, directory only for occupied groups (bitmap + rank, or Elias-Fano) | 64/1: 4.524 GB (EF), 4.529 GB (bitmap) (BS1_2) | Cuts 34.8 % vs fdir at the same payload | Payload (3.08 GB on documents) now dominates; a hit needs 6+ lookups vs 2 | ours | provisional (size model only), untested in search |
| Partitioned Elias-Fano (PEF) | Positions in Elias-Fano partitions, one byte per value | 128/8: 1.612 GB (H3, slow in lab: 90 ns/window). 64/1: 3.152 GB (BS1_1 model) | Sparse rows, any geometry | Values stay 8 bits; lab window decode ~8x slower than SIMDBP+window | paper (Ottaviano & Venturini 2014) | reference format `pef` in the bench |
| Other posting codecs | OptPFD, Simple16, Simple8b, VarintG8IU, Elias-Fano | 128/8: OptPFD 1.587 GB, Simple16 1.675, EF 1.919, G8IU 2.396 (H3) | Size | 400-600 ns/window in the lab | Parker's list | measured at 128/8 only |
| Residuals vs superblock max | Store superblock max minus value, packed per superblock | 64/1: 3.141 GB (BS1_1 model), saves 10 MB vs PEF | Superblocks whose values are close to their max | Most occupied superblocks hold 1-4 postings, so the width byte per superblock eats the gain | Parker | needs a real format |
| High/low nibble split | Separate position lists per nonzero nibble | 64/1: 3.851 GB (BS1_1 model) | | Positions are paid twice | paper (Mackenzie et al. 2022) | measured (model), loses |
| Superblock high nibble | High 4 bits stored once at the superblock, low 4 bits per document, corrections where the high nibble differs | **64/1: 2.884 GB (BS1_1 model), smallest so far**, 70 % of postings need a correction | All geometries | Correction rate grows with superblock size (61 % at 32, 77 % at 128) | Parker | needs a real format |
| Superblock collapse | Drop a superblock's block maxes when its bound is "tight", use the superblock max | 128/8: -55 to -158 MB (SBC1) | | Tight superblocks are rare; bitmap costs more than mild rules save | Parker | dropped at 128/8 (small) |
| Relative quantization | Block max as a k-bit fraction of its superblock max (lossy bounds) | 128/8: k=5 -174 MB at A +3.7 %, C +4.2 % (RQ1) | | Fixed read cost (+1.9 % A, +4.0 % C) plus looser bounds steer the approximate search | ours (SBC2) | understood, not adopted; lossy, so outside the BS1 lossless phase |
| Per-term codec choice | Pick the cheapest codec per term | 128/8: 2.5 GB mix (H4) | | Tag and dispatch cost | Parker | untested at 64/1 |
| Alternating dense/sparse blocks | arXiv 2611.28555 | none | | | paper (Parker's pointer) | untested |
| LACONIC second model | 4-bit query quantization model | none | | needs another dataset | Parker | morning question |

## Current best per geometry (offline size, lossless)

All block-size-1 rows are provisional (size models, not frozen-bench bytes; step back 2026-12-15).

| geometry | best layout | total bytes | vs SIMDBP | source | measured by frozen bench? |
|---|---|---:|---:|---|---|
| 128/8 | T56 + fdir | 2,644,480,130 | 0.216 x | C2 (also latency-confirmed) | no (hp-lab) |
| 64/1 | superblock high nibble | 2,884,345,778 | 0.077 x | BS1_1 size model | **no: model, needs a real format** |
| 32/1 | superblock high nibble | 2,922,388,242 | 0.075 x | BS1_1 size model | no |
| 128/1 | superblock high nibble | 2,858,876,625 | 0.078 x | BS1_1 size model | no |

Bench reference formats (on explore/bs1): `pairs` (plain 5-byte pairs, sanity only) and `pef`. Their full-data
rows are not in results.tsv yet.

## Open questions (ranked)

1. Do the BS1_1 size models hold as real formats in the frozen bench? Start with `pef` at 32/64/128 (prediction:
   within 0.5 % of 3.344 / 3.152 / 3.002 GB; the serialized row header is 12 bytes instead of 4).
2. Superblock high nibble as a real format: does 2.884 GB hold, and can the correction stream be cheaper
   (for example, corrections only where the high nibble is lower than the parent's)?
3. Can the superblock level be derived from the block level positions instead of stored separately?
4. Per-term choice between PEF and a group layout: where is the crossover by list length?
5. Values: bit-pack values per partition at the partition's max width instead of one byte each.
6. Alternating dense/sparse preprint: read and map onto the interface.
7. Which of these layouts are cheap to read? Blocked until the access simulator exists (supervised).
8. MORNING QUESTION (step back 2026-12-15): `parker_emails.md` is still the empty template, so every "Parker said"
   in program.md and this notebook rests on summaries. Please paste his emails verbatim. Default until then: treat
   the program.md summary as correct, and mark claims attributed to Parker as "from summary".
9. MORNING QUESTION (step back 2026-12-15): should program.md say that the first night runs one fair frozen-bench
   test per untested family before any refinement? Default: yes, I apply that order (see "Next tasks" below).

## Step back 2026-12-15 (budget nearly used up: dry run complete)

- Learned since last step back: nothing new about compression. The only task (20261215-04) was an orchestrator
  test; its benchmark was stopped at the 3-minute limit by design, so it wrote no row. results.tsv has zero
  measured rows, so every block-size-1 number in this notebook (2.884 GB high nibble, 3.152 GB PEF vs 37.488 GB
  SIMDBP at 64/1) is still a BS1_1/BS1_2 size model, round-tripped on 63 sampled terms, not a frozen-bench result.
- Drift: not yet, since nothing ran. But no family has a frozen-bench test. Untested anywhere at block size 1:
  per-list codec choice (5), alternating dense/sparse blocks (6), position sharing between levels (7), LACONIC (8),
  OptPFD/Simple16/G8IU (measured only at 128/8). Residuals and high nibble exist only as models.
- Biggest unknown: whether the model sizes hold as real stored bytes (headers, partition directories, correction
  streams). The 2.9-3.2 GB range vs Parker's 5.5-6 GB estimate is the whole story so far, and it is unverified.
  We are not yet working on it; the next task should be.
- Parker on the last three results: he would see none, and ask "what is the real size of PEF and your nibble
  split at 64/1, and how much of it is positions vs values?" He would also ask how fast any of it is to read,
  which we cannot answer until the access simulator exists.
- Program change: yes, small (morning question 9 above). No change to goal or families.
- Downgraded to provisional: all BS1 rows in "Current best" and the "understood" status of the 64/1 hybrid and
  compact-directory entries (models, never re-checked or challenged by a reviewer).
- Next tasks: (1) run reference `pef` at 64/1 in the frozen bench (answers the biggest unknown, minutes of
  compute, prediction 3.152 GB within 0.5 %); (2) superblock high nibble as a real format at 64/1 (current
  smallest model); (3) OptPFD positions at 64/1 (first fair test of family 1 beyond PEF).

## Backburner

- LACONIC model (needs data). Lossy bounds (RQ1 family) at block size 1. Superblock collapse at block size 1.

## Session log

- 2026-12-15: notebook seeded; frozen benchmark `bs1_bench` and reference formats `pairs`, `pef` added.
- 2026-12-15 21:07 (dry run): task 20261215-04 is a comment-only edit to `pairs` at 64/1, used to test the orchestrator.
  No research alternatives considered; the dry-run instructions fixed the task.
- 2026-12-15 21:14 (dry run end): 20261215-04 dropped, claim provisional; timeout path works, success path untested,
  no results.tsv rows. Planner review was refused write access (5 Edits), so no Decision was saved; see MORNING_REPORT.
