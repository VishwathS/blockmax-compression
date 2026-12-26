# HANDOFF

Three sections, written by the orchestrator (orch/run_night.sh) and the planner. `## Queue` holds up to
3 task blocks, each headed `### Task <id>`, written by the planner in one task turn and run in order by the
coder. The coder's reports are copied into `## Reports` (`### Report <id>`) by the orchestrator. In one review turn
the planner writes one `### Decision <id>` block per reviewed task into `## Decisions`. The orchestrator reads the
`key: value` lines exactly as shown, so keep them at the start of a line. Before a new queue is written, the
orchestrator copies this whole file to `handoffs/<id>.md` for every task of the old queue.

## Queue

### Task 20261225-04
id: 20261225-04
expected_minutes: 8
hard_limit_minutes: 24
geometry: 32/1,64/1,128/1

Format name to register: `bic_pfor32_sbp_res_dir` (file `src/bs1/formats/bic_pfor32_sbp_res_dir.rs`; "sbp" = superblock
positions stored). Benchmark: `bs1_bench --format bic_pfor32_sbp_res_dir --sb 32,64,128`.

1. Question. What does it cost to let a reader get all superblock maxima of a term without touching the document level,
   when the rest of the index is our smallest layout with a directory? Serves the goal: search reads all superblock
   maxima first, and the smallest measured layout that allows both kinds of read (`sb_containers`) is far from the best.

2. Hypothesis and mechanism. Today the superblock level stores only the maxima; which superblocks they belong to is
   derived by decoding every document position. Storing the list of occupied superblock numbers as well removes that
   dependency. Interpolative coding should store this list more cheaply than the lab's partitioned Elias-Fano did,
   because occupied superblocks also come in runs, and a run costs almost nothing.

3. Prediction, written before the run. There are about 462 / 348 / 255 million occupied superblocks at 32 / 64 / 128
   (estimated from bits per maximum). Lab Elias-Fano spent 241.9 / 163.9 / 107.3 MB on their numbers (measured,
   20261215-10). Interpolative coding was 17 % smaller on document positions, so about 202 / 138 / 92 MB here (range:
   from 30 % below the Elias-Fano numbers up to equal).
   blocks= exactly 2,313,889,579 / 2,385,327,571 / 2,440,957,992 (same bytes as `bic_pfor32_sbd_res_dir`).
   superblocks= 449,956,328 / 341,157,097 / 251,568,855 (same row) plus 4 bytes per non-empty term (at most 114,552)
   plus the new positions: about 652 / 479 / 344 MB.
   Total about 2,966 / 2,865 / 2,785 MB (at 64/1 between 2,841 and 2,891).

4. What changes, what stays fixed. Baseline: `bic_pfor32_sbd_res_dir` (20261224-03). Only the superblock level changes.
   For a non-empty term it becomes: a u32 with the byte length of the old superblock bytes; the old superblock bytes,
   unchanged (maxima, sampled offsets, count); then `bic_vpack32_sbd::write_positions` applied to the list of
   occupied superblock numbers (the first fields of `superblock_maxima`). An empty term stores what the baseline stores.
   `enc.blocks` stays byte-identical, including its rank field. `decode_superblocks` must use `enc.superblocks` only and
   never read `enc.blocks`. `decode_blocks` may rebuild the old superblock bytes and call the baseline.
   Unit tests: `enc.blocks` equals the baseline's; the old superblock bytes are found unchanged inside the new ones;
   `decode_superblocks` gives the right answer when `enc.blocks` is replaced by an empty vector; the existing
   `read_superblock` works on the recovered old bytes; empty term, one posting, more than 128 and more than 256 occupied
   superblocks, dense and sparse lists. Existing helpers may be made `pub(super)`; do not change their behaviour.

5. Measurement and baseline. Exact bytes and round trip of all terms. Lead with the superblocks= difference from
   `bic_pfor32_sbd_res_dir` in MB and in bits per occupied superblock. Then the total against `sb_containers` (3,801.0 /
   3,455.6 / 3,199.7 MB, the smallest measured row whose layout allows both reads), dense `simdbp`, and `pef`.

6. Success: round trip on all terms, blocks= exact, and a total below `sb_containers` at every S. Failure of the
   hypothesis: the new positions cost more than lab Elias-Fano's. Suspicious: less than half of the Elias-Fano numbers;
   check for missing bytes first. Limits to state in the report: there is no directory over the new superblock
   positions, so they are read from the term's start; read cost is not measured. Stop: do not remove the rank field
   (4 bytes per 128 postings, 46,963,056 B by arithmetic) and do not tune the directory in this task.

7. Run time. The baseline took 234 s in the benchmark; planned 8 minutes, hard limit 24.

## Reports

### Report 20261225-04
id: 20261225-04
branch: exp/20261225-04
commit: d412d5d
format: bic_pfor32_sbp_res_dir

**What it stores.** The document level is the same as in `bic_pfor32_sbd_res_dir`. For a non-empty term, the
superblock level holds a u32 length, then the baseline's superblock bytes unchanged, then the list of occupied
superblock numbers in binary interpolative coding. Superblock maxima can now be read without the document level.

**Tests.** Unit-test gate PASS, including the 3 new tests (`empty_and_single`, `many_occupied_superblocks`,
`dense_and_sparse`). They cover `decode_superblocks` with `enc.blocks` empty and `read_superblock` on the
recovered old bytes.

**Job.** DONE, rc 0, 4 min 0 s (228.8 s in the benchmark; 8 min planned).
28,638 terms, 8,841,823 docs, 1,500,950,638 postings. Term dictionary not counted.

| geometry | total bytes | blocks= | superblocks= | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 2,966,907,376 | 2,313,889,579 | 653,017,797 | 15.8135 | yes |
| 64/1 | 2,863,819,563 | 2,385,327,571 | 478,491,992 | 15.2640 | yes |
| 128/1 | 2,781,849,487 | 2,440,957,992 | 340,891,495 | 14.8271 | yes |

**Against the baseline (20261224-03).** `blocks=` is exactly equal. `superblocks=` grows by 203.1 / 137.3 / 89.3 MB
at S = 32 / 64 / 128 (includes the u32 per non-empty term, at most 0.11 MB).
- Per occupied superblock that is about 3.5 / 3.2 / 2.8 bits. The counts (462 / 348 / 255 million) are the task's
  estimates, not measured here.
- Lab Elias-Fano spent 241.9 / 163.9 / 107.3 MB on these numbers, so this is 16-17 % smaller, in line with the
  predicted 202 / 138 / 92 MB.

**Other rows (totals).**
- `sb_containers`: this format is smaller by 834.1 / 591.8 / 417.8 MB.
- `pef`: smaller by 377.7 / 288.4 / 220.5 MB.
- dense `simdbp`: about 13 times smaller.

**Against the task's criteria.** Success: all terms round trip, `blocks=` is exact, and the total is below
`sb_containers` at every S. The totals are within 4 MB of the predicted 2,966 / 2,865 / 2,785 MB.

**Limits and notes.**
- There is no directory over the new superblock positions, so they are read from the term's start.
- Read cost was not measured.
- `decode_blocks` copies both byte vectors before calling the baseline. This does not change sizes, but it would
  matter if this decoder were timed.
- As instructed, the rank field was kept and the directory was not tuned.
- Nothing is unfinished.

## Decisions

### Decision 20261225-04
id: 20261225-04
decision: KEEP
reason: gate PASS, job rc 0, all terms round-trip at 32/1, 64/1 and 128/1, document level byte-identical to the baseline, added superblock positions counted (+203.1 / +137.3 / +89.3 MB, as predicted)
claim: provisional
