# Research program: block-max compression at block size 1

Owner: Vishwath Shankar (UCSB, Parker Carlson's lab). The planner reads this every turn; only Vishwath changes it.
Sources: Parker's emails (`parker_emails.md`), `~/lsp-work/checkpoints/` (C2, SBC1, SBC2, RQ1, BS1_feasibility,
BS1_1, BS1_2), `NOTEBOOK.md`.

## Direction

Parker's search code keeps, for every term, a "block max" per block of documents and a "superblock max" per larger
span. At block size 1 (one document per block) the block level holds one value per document, so the block maxes
are the term's postings themselves. Parker considers the separate forward index a dead end in this design. The
question is how small both levels can get without losing any value, and which layouts stay cheap to read.

Geometry is written `S/1`: superblocks of S documents over blocks of 1 document. Order of work: **64/1 first**,
then 32/1 and 128/1.

Comparisons for Parker are against his SIMDBP baseline at the same geometry, never against raw bytes.
Reference numbers (BS1_1, BS1_2, offline byte counts, both levels, 64/1):

| layout | 64/1 total | note |
|---|---:|---|
| SIMDBP (Parker's format, 256-value groups) | 37.488 GB | baseline for Parker |
| T56 + fused directory (current 128/8 best, applied to 64/1) | 6.939 GB | directory entries for empty groups dominate |
| T56 with a directory over occupied groups only (Elias-Fano) | 4.524 GB | BS1_2 |
| Partitioned Elias-Fano positions + 1 byte per value | 3.152 GB | BS1_1 |
| superblock high nibble + block low nibble + corrections (`sb_high_nibble`) | 3.114 GB | measured by the frozen benchmark (20261215-07), size only |
| Parker's figure for 64/1 | ~5.5-6 GB | from his email |
| compressed inverted index (reference) | ~1.5-2 GB | container contents not verified |

Except for the row marked measured, these earlier numbers came from size models in `examples/bs1.rs`. From now on
every number comes from the frozen benchmark (below), which stores real bytes and round-trips every term. Expect
small differences from the BS1 tables (for example a 12-byte instead of 4-byte PEF row header).

## Phase now: offline formats (unattended loop)

**Queue (Vishwath, 2026-12-25; replaces the queue of NOTEBOOK question 30).** Every result reports size AND replay
time (`results.tsv`, `timing.tsv`; 64/1, configs A and C). Target: within about +10 % of dense SIMDBP's replay time, at the
smallest size. This replaces the "size and correctness only" lines further down. One format per task, at most 2 tasks per
family per night; what does not fit moves to the next night.

Starting points (64/1; replay medians of 2026-12-25, lab replay, kept terms only):

| layout | size | A | C |
|---|---:|---:|---:|
| dense SIMDBP | 37.488 GB | 425 us | 260 us |
| `t56_fdir` | 6.939 GB | 307 us | 175 us |
| `sb_containers` | 3.456 GB | 695 us | 468 us |
| `pef` | 3.152 GB | 915 us | 559 us |

1. **Mix by query traffic** (family: mix). The busiest terms in `t56_fdir`, all others in a smaller layout. Six tasks, in this
   order, so three nights: the top 1 %, 5 %, 20 % with `sb_containers`, then the top 1 %, 5 %, 20 % with `pef`.
   - Traffic comes from the held-in query ids only. `codecs::lab::query_traffic::rank(postings)` gives a term's place
     (`TOP_1`, `TOP_5`, `TOP_20` are the cut-offs), because a format is not told which term it encodes.
   - The choice must be stored in the term's own bytes and counted, since a decoder has only those bytes.
   - The synthetic test lists are never busy terms, so the task needs its own unit tests of the `t56_fdir` side.
   - The replay uses all dev queries, held-in ones included, so say in the report that the time is slightly favourable.
2. **T56-style superblock level with an `sb_containers` document level** (family: mixed levels; one task). `sb_containers`
   finds its containers through numbers, counts and offsets in its superblock level. They are still needed, so say
   where they go and count them.
3. **T56 with directory entries only for non-empty groups, timed** (family: T56 groups; two tasks).
   - Bitmap + rank: this is the existing `t56_bitmap` (4.529 GB), which has no readers. The task adds only its reader file
     and registration line, with `bs1_bench --format t56_bitmap` as the job. That is new work, not a redundant format.
   - Elias-Fano: a new format with the same group bytes.
4. **Faster and smaller `sb_containers`** (family: containers; two tasks).
   - A SIMD-tuned reader. The present reader is frozen, so register a new format name (for example `sb_containers_simd`)
     that stores the same bytes and has its own reader. Its bytes are identical on purpose: judge it on replay time, and
     do not drop it as redundant.
   - `sb_containers` with packed values instead of one byte per value.

Suggested first night: 1 (top 1 % and top 5 % with `sb_containers`), 2, 3 (both), 4 (both).

**Frozen:** no new size-only refinement of the interpolative/patched (BIC/PFOR) layouts. 20261225-05 (`bic_huff_sbd_res`)
and 20261225-06 (`simple8b_pfor32_sbd`) were never run and are parked: their texts are in `handoffs/20261225-05.md`.

Later, after breadth: cheaper directory, superblock-level compression, faster position code.

**Rule:** Breadth phase: at most 2 tasks per method family per night; tasks expected to save under 2% are low
priority; every method gets a plain-language catalogue entry explaining where it wins, where it loses, and why.

All comparisons are size and correctness only until the access simulator exists (see below). Formats without a
directory are not directly comparable to searchable ones (formats with a counted directory); every report keeps the
two groups apart.

Goal: understand which representations save space at block size 1 and why. Breadth before depth: every method
family below gets one fair test before any family gets a third refinement round.

Measurement, the only one used overnight: `examples/bs1_bench.rs` (FROZEN). It streams
`/home/sammy/BMP/data/bp_spladev3.ciff` (28,638 terms, 8,841,823 documents, 1,500,950,638 postings), encodes every
term with one format, and records exact stored bytes of both levels (every header and directory counted; the term
dictionary is excluded for all formats alike), bits per posting, and a lossless round trip of all terms. It
writes the `results.tsv` row itself.

- `decode_proxy_ns` is **NA** until a query-driven access simulator exists. That simulator will be built later
  in a supervised session, not overnight. Until then the planner compares **size and correctness only**, and
  every report says so. Lab speed is a filter, never a verdict (it misled this project twice).
- Future nights may report the access simulator's counts (`examples/bs1_access.rs`, kept terms only) alongside size (still not times).
- A new format is added as `src/bs1/formats/<name>.rs` behind the `Bs1Format` interface (`src/bs1/mod.rs`,
  FROZEN), registered in `src/bs1/formats/mod.rs`. The generic tests in `tests/bs1_formats.rs` (FROZEN) cover it.

## Method families to test (each needs at least one fair test)

1. Posting-list codecs at both levels: Partitioned Elias-Fano (reference `pef`), Elias-Fano, OptPFD, Simple16/8b,
   VarintG8IU, bit-packed groups. Values stored plainly or bit-packed.
2. Residuals: superblock max minus block value (Parker). Residual zero means "equals the max".
3. Value splitting: high and low bit lists (term impact decomposition, Mackenzie et al. 2022). Variants: separate
   lists, or high bits at the superblock level with low bits at the block level plus corrections (Parker).
4. Group layouts from the 128/8 work: dense/sparse hybrid groups (T32/T56), with compact directories over
   occupied groups only (bitmap + rank, Elias-Fano).
5. Per-list codec choice: pick the smallest layout per term (and per level), paying a tag.
6. Alternating dense and sparse blocks (arXiv 2611.28555 preprint).
7. Position sharing between levels: the superblock level is implied by the block level; how much of it can be
   derived instead of stored?
8. Second model: LACONIC (4-bit query quantization). Needs another dataset, so it is a morning question, not
   overnight work.

## Latency budget (from Parker)

Any change under about **+10 %** latency, about 200 us per query at k = 1000, is acceptable if the size
reduction is worth it. Size matters most; speed is a budget, not a target. Test configurations:

- **A**: k 1000, gamma 1000, beta 0.33, mu 1e-4
- **C**: k 10, gamma 250, beta 0.33, mu 1e-4

Config B is retired. Latency is only measured end to end in search (later, supervised). It is not measured
overnight.

## Constraints

- Machine rules: `~/lsp-work/AGENTS.md` and `~/lsp-work/CLAUDE.md` (no deleting, no sudo, Parker's data and repo
  read-only, one heavy job at a time).
- Offline jobs: 30 GB disk floor, `nice -n 10`, `taskset -c 2`, under 40 GiB virtual memory. A full benchmark
  pass takes a few minutes and under 100 MB RSS.
- No index builds, no search runs, no hp-lab changes in the overnight loop. Those need Vishwath.

## KEEP / DROP rule

- **KEEP** (merge into the base branch): any format that passes the full round trip on all terms and the unit
  tests, even if it is not the smallest. The method catalogue keeps working code.
- **DROP** only broken work (round-trip failure, failing tests, wrong byte accounting) or redundant work
  (byte-identical layout to an existing format), with the reason written in `decisions.tsv`.
- "Best per geometry" is tracked separately in `NOTEBOOK.md` and does not decide KEEP.
