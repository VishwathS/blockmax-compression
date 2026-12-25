# Access simulator: approved build plan

Approved by Vishwath 2026-12-25 and built the same day. Code: `src/access/`, `examples/bs1_access.rs`,
`tests/access.rs`. Results: `~/lsp-work/results/sim/`, summary in `~/lsp-work/checkpoints/SIM1.md`.

**1. Query side** (each rule will cite Parker's file:line)
- **Queries:** load the 6,980 queries in `spladev3_queries.dev`. A weight is the token's repeat count, rescaled if above 128.
- **Kept terms:** the top ceil(0.3333 x terms) by weight, with ties broken by term id as in the K1 runs.
- **Bound weights:** scaled to at most 32 and rounded up. That is what his code does, so I'll follow it rather than a
  strict 5-bit range (maximum 31).
- **Threshold:** needs each term's k-th largest impact. The 128/8 grid doesn't hold that, so one CIFF pass collects it.
- **Selection:** I'll copy the 16-bit saturating sums, the mu rule and the top-gamma heap, including how it handles ties.

**2. Validation first**
- Compare the 128/8 superblock grid's selections with `K1_trace_cA.trace`, reporting matches for terms, superblocks and
  whole queries.
- Below 99% on terms or superblocks, I stop and show you. Otherwise I continue to the end.
- Config C, 32/1 and 64/1 have no trace, so they rest on the same code. The summary will say so.

**3. Reads at 32/1, 64/1 and 128/1**
- The first CIFF pass collects maxima and thresholds, then selects superblocks. The second encodes one term at a time and
  replays its reads.
- One-superblock reads cover only pairs where the term occurs, as you asked. I'll also report the number of empty pairs,
  because Parker's loop reads those too.

**4. Counting**
- **No uncounted reads:** readers get bytes only through a probe that logs every range. Every answer is checked against
  the postings, and one wrong answer fails the run.
- **Bytes:** distinct bytes per query and term.
- **Regions:** touched ranges more than 64 bytes apart.
- **Values decoded:** includes those thrown away, and is also split into positions, impacts and directory entries.
- **Two versions:** the headline keeps each term's last decoded group, as search does. The other keeps nothing between reads.
- **Dense SIMDBP:** Parker's cursor unpacks every group width of a term before its first read, about 17 KB per term at the
  document level. I'll count that.
- **New readers:** `pef`, `t56_fdir` and `bic_pfor32_sbp_res_dir` have no one-superblock reader, so I'll write them using
  only the bytes already stored.
- **Full decode:** `bic_pfor32_sbd_res_dir` needs every document position to read all maxima, so it reports "full decode
  from the term's start".

**5. Output**
- Six `results/sim/access_<geometry>_<config>.tsv` files and `checkpoints/SIM1.md`, all marked "kept terms only" and
  "counts, not times".

**6. Tests and commit**
- **Tests:** hand-computed counts per layout, real terms, heap ties, saturation, and empty or one-posting terms.
- **Code:** a new `examples/bs1_access.rs` plus modules beside the formats. The frozen files and `results.tsv` stay unchanged.
- **Commit:** add your line to `program.md`, update `simulator_plan.md` where this differs, run all tests, then commit on
  `explore/bs1` as you. No AI trailer, no push.

**Disk floor:** 60 GB for this simulator (user decision 2026-12-25, in CLAUDE.md).

**Notes added with the approval**
- The selection follows the SIMDBP path's unsigned comparisons, not the raw path's signed pre-check in `live_block.rs`.
- Empty (term, superblock) pairs stay reported separately.

**Differences in the build**
- The modules are in `src/access/`, not beside the formats, because `src/bs1/mod.rs` is frozen.
- A third count, "cursor with empty pairs", gives the cost of Parker's loop when it also reads the empty pairs.

## Earlier design (2026-12-25, before the build; the approved plan above wins where they differ)

Written 2026-12-25 for a supervised session with Vishwath. Answers NOTEBOOK questions 7 and 29(a).

### What it answers

Our smallest layouts with a path for both of search's reads are about 2.9 GB at 64/1. How much data must search touch
and decode in them, compared with Parker's dense SIMDBP (37.5 GB) and with `sb_containers` (3.46 GB)?

It replays the reads of real queries and counts the work. It does **not** measure time. A count can rule a layout out or
rank layouts; only an end-to-end search can say a layout meets the +10 % budget.

The two reads, per kept query term:
- **All maxima:** every superblock maximum of the term. Done once per query and term.
- **One superblock:** the document values of one chosen superblock. Done for every (chosen superblock, kept term) pair,
  including pairs where the term has nothing there, because the reader must find that out.

### Inputs

| input | source | note |
|---|---|---|
| postings, superblock maxima | `/home/sammy/BMP/data/bp_spladev3.ciff`, streamed | maxima from `superblock_maxima` in `src/bs1/mod.rs`, for S = 32, 64, 128 |
| queries | `/home/sammy/BMP/data/spladev3_queries.dev` | 6,980 queries; a term's weight is how often its token is repeated |
| config A | k 1000, gamma 1000, beta 0.33, mu 1e-4 | |
| config C | k 10, gamma 250, beta 0.33, mu 1e-4 | |

No index build and no `search` run is needed.

### Step 1: which superblocks each query reads

This depends on S and the config, not on the layout, so it is computed once and reused. It copies the rules in Parker's
`src/search.rs`, `src/query/mod.rs` and `src/query/topk_heap.rs`:
1. Weights: count tokens, and rescale if the largest count is above 128. Sort by weight, ties by term id (the
   `--stable-term-order` rule in hp-lab). Keep the first ceil(beta x terms), about 8.5 of 24.5 terms on average.
2. Start threshold: the largest over kept terms of (k-th largest impact of the term x bound weight). Bound weights are
   rescaled to at most 32 and rounded up, as in his code.
3. Superblock bound: the sum of maximum x weight, in saturating 16-bit arithmetic.
4. Keep the gamma highest superblocks strictly above the threshold, using a copy of his heap so ties at the cut match.
   Then sort by superblock number. His "always keep" test (bound above threshold / mu) is copied too; at mu 1e-4 it
   can only fire when the start threshold is below 7.

Output: one access-list file per (S, config), holding kept terms and chosen superblocks per query. At most 4 bytes x
gamma x 6,980 queries plus terms: about 28 MB for A and 7 MB for C, so about 105 MB for all six.

**Check before anything else:** `logs/K1_trace_cA.trace` holds the superblocks real search chose for the first 500
queries at config A with 128-document superblocks. Superblock choice does not depend on the block size, so our 128/1
lists must match it exactly. If they do not, stop. (That run used beta 0.3333, not 0.33; both keep the same
number of terms for queries below about 100 terms. Use 0.3333 for this check.) Config C and S = 32 and 64 have no trace, so they rest on the same code.

### Step 2: what is counted per layout

Stream the CIFF again. Encode each kept term with the layout, then replay that term's reads from every query, in
superblock order. Terms do not share state in search, so going term by term gives the same counts as going query by query.

For each of the two reads:

| count | meaning |
|---|---|
| bytes touched | distinct stored bytes read, directory and headers included |
| cache lines | distinct 64-byte lines holding those bytes, closer to what memory really moves |
| items decoded | positions, values, maxima and directory entries produced, listed separately, **including those thrown away** |
| useful items | the ones the query needed; decoded / useful is the waste factor |
| empty reads | one-superblock reads that found nothing, and their share of the cost |

Each one-superblock count is reported twice: **cold** (nothing remembered between reads) and **cursor** (the last decoded
group or frame of that term is kept). Real search keeps it: in the 128/8 trace, 55.5 % of config A reads hit the
group the same term had just decoded. The cursor number is the fair one for ranking.

The counts must be hard to get wrong:
- A reader gets the stored bytes only through a `Probe` that logs every range handed out, so no byte can be read uncounted.
- Every answer is compared with the reference from the postings. One wrong answer fails the run.
- Hand-computed cases as unit tests: dense SIMDBP reads one whole 256-value group per read (32 bytes per bit of width).

### Step 3: output

One table per geometry and config, sizes from `results.tsv`, everything else per query (mean, with p50 and p95 in the file):

| layout | size GB | all maxima: KB / lines / items | one superblock (cursor): bytes / lines / items per read | waste factor | total KB per query | vs dense SIMDBP |
|---|---|---|---|---|---|---|

First layouts: `simdbp`, `t56_fdir`, `sb_containers`, `bic_pfor32_sbp_res_dir`, then `bic_pfor32_sbd_res_dir` to show the
cost of not storing superblock positions. A layout without its own reader gets a "decodes the whole term" row, marked as
such. That is what it would cost today, not its best possible reader.

Files: `research/access.tsv` (one row per layout, geometry and config) and a JSON summary beside the bench summaries.

### How it plugs into the frozen benchmark

`bs1_bench.rs`, `src/bs1/mod.rs` and the `results.tsv` header stay unchanged. The simulator sits beside them:
- `src/bs1/access.rs`: the `Probe` and an optional trait `Bs1Access` with `read_all_maxima` and `read_superblock`.
  `Bs1Format` is not extended, so existing formats compile as they are.
- `src/bs1/readers/<name>.rs`: one reader per layout, with a registry like the formats one.
- `examples/bs1_access.rs`: steps 1 to 3, using the same `--format`, `--sb`, `--task` and `--commit` flags. It joins with
  `results.tsv` on format, geometry and dataset, and refuses a layout with no lossless row there.
- `decode_proxy_ns` stays **NA**. The simulator gives counts, and turning them into nanoseconds needs a calibration we
  do not have. Lab speed has misled this project twice.

After you approve the first table: add the simulator files to `orch/FROZEN_BENCH.sha256`, allow `bs1_access` as a second
job in `orch/run_night.sh` (today it accepts only `bs1_bench`), and let the coder add readers but not touch the counting.

### Order of work, with a stop after each

1. Step 1 and the trace check at 128/1, config A.
2. `Probe`, plus readers for `simdbp` and `sb_containers`. Check the counts by hand on a few terms.
3. Readers for `bic_pfor32_sbp_res_dir` and `t56_fdir`, which have none today. Full table at 64/1, then 32/1 and 128/1.
4. Freeze and connect to the night loop.

### Limits

- No timing: branchy or bit-by-bit decoding (interpolative coding) can cost far more per item than SIMD unpacking.
  Items are kept apart by type for this reason and never added into one score.
- One dataset in one document order. Both reads get cheaper when documents are clustered, as they are here.
- Hardware prefetching and competition between terms for the cache are not modelled.

### Questions for Vishwath

1. Without a forward index, how are the final document scores completed for the 67 % of query terms that beta drops?
   If search must also read those terms for the surviving documents, that is a third read. Default: count kept terms
   only and say so in every table.
2. Residual layouts need the superblock maximum again when they read values. May search keep it from the all-maxima
   read? Default: no, count the bytes again; add a second column if it matters.
3. What would rule a layout out? Default: no fixed limit until the first table exists.
