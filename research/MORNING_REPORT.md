# Morning report: night dry-20261224-1757 (DRY RUN)

Written 2026-12-24 by the planner at the end of the session. Stop reason: dry run complete.
Session: 2026-12-24 17:57:42 to 18:07:56 (budget 1 h, stop was due at 18:57:42).
Sources: `logs/orch/dry-20261224-1757/` (digest-morning.md, night.log, status_trail.log), `research/HANDOFF.md`,
`research/decisions.tsv` rows 18-19, `research/results.tsv`, `research/NOTEBOOK.md` (summary sections, step back
2026-12-24, session log), `bmc-exp/.orch/20261224-02/objections.md`, `loop/STATUS.md`.
The previous report (real night 20261215-2219) is kept as `research/morning/MORNING_REPORT.20261216-1157.md`
(untracked in git; commit it if you want it in history).

**Results are size and correctness only, and tonight there are none.** `decode_proxy_ns` is NA in every row, so
nothing in this project says anything about speed yet. Tonight added no results.tsv rows at all.

## 1. Summary

This was a pipeline test, not research. The planner queued two comment-only tasks, the coder made the edits, both
passed the unit-test gate, and both got their own branch and commit. Both benchmark jobs were then replaced by the
orchestrator's fixed test job (sleep 240 s with a 3 min limit), and both were stopped at 180 s as designed. So we
now know that the edit, gate, branch, commit, timeout stop and DROP review steps work. We do not know yet whether a
job that finishes is read back correctly (summary.json, results.tsv row, KEEP merge). The current best did not
change: at 64/1 the smallest measured index is still `bic_pfor32_sbd_res`, 2,533,138,152 B (0.0676 x dense SIMDBP),
provisional, with no access aid counted.

## 2. Tasks tried

| id | question | prediction | result | kept or dropped | claim | reason |
|---|---|---|---|---|---|---|
| 20261224-01 | Does the orchestrator run one coder task end to end? | build and tests pass; `pairs` bytes unchanged, round trip yes | gate PASS; job TIMEOUT at 180 s; no rows | DROP | provisional | comment-only change, nothing to merge; only gate, branch, commit and timeout stop were exercised |
| 20261224-02 | Does a second queued task run on its own branch, independent of the first? | build and tests pass; `simdbp` 64/1 total equal to row 20261215-08 | gate PASS; job TIMEOUT at 180 s; no rows | DROP | provisional | the job ran the fixed test command (`--format pairs`), not simdbp, so independence of the job step is not shown |

Claim status comes from the devil's advocate answers in NOTEBOOK.md ("Challenges 20261224-01/-02"). For 01, three
of four objections led to downgrades: the claim is "gate, branch, commit and timeout stop verified", not "end to
end". For 02, two were downgraded (the job ran pairs; per-task JOB_CMD is unverified) and two answered (the
"37,488 MB" figure was rounded, so a future byte-equality task must quote the exact total from row 20261215-08).
Neither claim is "established".

One more problem with task 02's prediction, noticed while writing this report: the dry-run jobs read the small
smoke file (`tests/data/bs1_smoke.ciff`, dataset `smoke4`), not bp_spladev3. So even a finished job could never
have matched the 37.5 GB bp_spladev3 row. A dry-run byte check needs a smoke-data reference, not row 20261215-08.

Held for review: none. Not run: none. Nothing carries over to the next night from this queue.

## 3. Method catalogue changes

None. No new format was written tonight. The two tasks touched existing formats with one comment line each:
- `pairs`: each posting stored as a plain (document position, value) pair, about 5 bytes per posting. A sanity
  format, never a candidate. Still has no results.tsv row.
- `simdbp`: Parker's SIMD bit-packing laid out as one dense row per term per level. Unchanged; its measured rows
  are 20261215-08.

No catalogue entry, family count or current-best line changed. The step back asks that dry-run tasks never change
them (morning question 20).

## 4. Current best per geometry, against SIMDBP (unchanged tonight)

"vs dense SIMDBP" divides by the measured `simdbp` rows (20261215-08: 39,190 / 37,488 / 36,440 MB at 32/1, 64/1,
128/1). That is Parker's format stored densely at block size 1, not the layout behind his ~5.5-6 GB estimate for
64/1 (morning question 9). All rows are bp_spladev3 in BP order, size only, provisional.

Bare (no way to jump to one superblock's window without decoding the term's earlier positions):

| geometry | layout | total bytes | vs dense SIMDBP | row |
|---|---|---:|---:|---|
| 32/1 | bic_pfor32_sbd_res | 2,568,711,311 | 0.0655 x | 20261216-07 |
| 64/1 | bic_pfor32_sbd_res | 2,533,138,152 | 0.0676 x | 20261216-07 |
| 128/1 | bic_pfor32_sbd_res | 2,500,637,523 | 0.0686 x | 20261216-07 |

With random access (a directory is stored and its bytes are counted; any single read touches a bounded number of
bytes):

| geometry | layout | total bytes | vs dense SIMDBP | row |
|---|---|---:|---:|---|
| 32/1 | bic_pfor32_sbd_dir | 2,916,895,091 | 0.0744 x | 20261216-06 |
| 64/1 | bic_pfor32_sbd_dir | 2,808,095,860 | 0.0749 x | 20261216-06 |
| 128/1 | bic_pfor32_sbd_dir | 2,718,507,618 | 0.0746 x | 20261216-06 |

The residual version with the same directory would be about 2,763.8 / 2,726.5 / 2,692.6 MB. That is ESTIMATED
(bare residual row plus the measured directory bytes), not measured. Next smallest with a counted directory:
`t56_bitmap`, 4,809,821,309 / 4,528,985,455 / 4,304,809,601 B (20261216-02). 128/8 is unchanged: T56 + fixed
directory, 2,644,480,130 B, 0.216 x SIMDBP (C2, latency-checked in search).

## 5. Morning questions (default already applied in brackets)

Each from NOTEBOOK.md "Open questions". Where there is no program.md change, it says so.

| # | question | proposed program.md change | default applied |
|---|---|---|---|
| 8 | program.md asks for reference rows for `pairs` and `pef`; each job runs one format. Run `pairs`? | none | `pef` measured; `pairs` row skipped (sanity format only) |
| 9 | Which layout does Parker's ~5.5-6 GB at 64/1 assume (hybrid groups with his directory?) | none | report "vs dense SIMDBP (measured)" and beside it "vs T56 + fixed directory hybrid (model, 6.939 GB)" |
| 10 | program.md's reference table: (a) "superblock high nibble 2.884 GB" is wrong (measured 3.114 GB); (b) add a measured compressed inverted index row as a fair second reference | fix (a); add (b) | lead with dense SIMDBP, always give "vs pef"; 2.884 GB treated as superseded; ~1.5-2 GB inverted index quoted as unverified |
| 11 | Must formats whose reads need a rank or offset count an access aid? | require a counted sampled aid, or two totals "bare" and "with aid" | next task touching sbd/res formats adds a counted aid; current-best table says "no access aid counted" |
| 12 | Can you put the alternating dense/sparse preprint (arXiv 2611.28555) or its layout in research/? | none | family 6 waits |
| 14 | May a format write its own counters file (positions, values, headers, padding), unchecked by the frozen bench? | allow a per-format counters file | keep estimating by subtraction, label splits "estimated" |
| 18 | Breadth rule is read per family, so one stack has had eight refinement rounds | count refinements per stack; freeze BIC/PFOR until (a) a fast block codec for positions, (b) an order-0 entropy coder for values, (c) a measured T56 + fused directory row exist | no further BIC/PFOR refinement; next tasks come from (a)-(c) |
| 19 | (DRY RUN review) Confirm `--sleep-secs` and the JOB_CMD rewrite are reachable only in DRY RUN mode, and run one more dry run with a short sleep on a format with a known row | none (orchestrator, not program.md) | orchestrator treated as verified for gate, branch, commit and timeout stop only; a real night may start, its first KEEP merge gets checked by hand |
| 20 | (step back 2026-12-24) program.md has no rule for dry runs | add "a dry run is a pipeline test only; its tasks never change the catalogue, the current-best table or family counts; `--sleep-secs` is allowed in JOB_CMD only in DRY RUN mode" | dry-run rows and decisions ignored for research; question 18 stays in force |
| LACONIC | Second model (4-bit query quantization) needs another dataset. Can you get or point to it? | none | family 8 waits |

Note for question 19: the second dry run should compare against a smoke-data reference, since dry runs read
`bs1_smoke.ciff`, not bp_spladev3 (see part 2).

## 6. Plan for the next session

1. If you run another dry run first: one task on `simdbp --sb 64` with a sleep shorter than the limit, checking
   that summary.json is read, a results.tsv row is appended (smoke data), and a KEEP merges. This closes question 19.
2. Real night, from the step back (same list as 2026-12-16, nothing tonight changed it):
   - Block positions in 128-posting OptPFD blocks of document gaps, with the `bic_pfor32_sbd_res` values, to price
     BIC's size edge against a fast codec (method family 1).
   - Values in a per-term static canonical Huffman code, the order-0 entropy reference for every value coder.
   - A measured T56 + fused directory row at 32/1, 64/1, 128/1 (method family 4).
3. Still blocked: any speed claim (needs the access simulator), family 6 (preprint), LACONIC (data).

## 7. What went wrong, and resource use

- Failed runs: both jobs (20261224-01 at 18:01:38, 20261224-02 at 18:05:22) TIMEOUT at 180 s, expected 60 s. Both
  were the deliberate fixed test job (`--sleep-secs 240`). The orchestrator sent TERM to its own process group and
  the group ended on TERM both times; no KILL was needed.
- Job command: the night log says for both tasks "job.env from the coder was `bs1_bench --format pairs --sb 64
  --sleep-secs 240`; using the fixed test job". For task 02 the coder's task was simdbp, so either the coder copied
  task 01's job.env or the log prints the rewritten command rather than the coder's. Worth checking with question 19.
- Usage-limit wait: planner-review hit a usage/rate limit at 18:05:57; idle until 18:06:57 (1 min, nothing queued
  for the coder). The retry at 18:06:57 succeeded.
- Other idle time: none. The session stopped at 18:07:56, 49 min before its budget ran out, because the dry run was
  complete.
- Permission refusals: none logged. Both coder report turns said Bash was limited in that turn, so the coder ran no
  tests of its own; the orchestrator's gate covered that.
- Missing file: the night log says objections for 20261224-01 were written to `bmc-exp/.orch/20261224-01/objections.md`,
  but that file does not exist now (the one for -02 does). The review's answers to it are in NOTEBOOK.md, so nothing
  was lost from the record, but the file itself is gone or was never kept.
- Planner runs: 4 of 20 (task 1, devil's advocate 1, review 1, step back 1), plus this morning turn (exempt from the
  cap). Coder runs (claude, model sonnet): 4 of 20 (implement 2, report 2).
- program.md guard events: none.
- Disk and load (every reading in the night log): disk free 134 GB at 17:57:42 and at every check-in through 18:05:22.
  That is above the orchestrator's 30 GB floor but below the 150 GB floor that every other job script uses, so
  scripts like `ordering_pipeline.sh` would refuse to start right now. load1 between 0.08 and 1.43 (highest 1.43
  before job 02); MemAvailable 60 GB throughout; 4 sessions logged in, all vishwath. No load or memory event.
- Pushes: `dryrun/20261224-01`, `dryrun/20261224-02` and `dryrun/base-dry-20261224-1757` pushed by the orchestrator.
  Backups made: rules snapshot `backups/orch-rules-2026-12-24-175742.tgz`, hp-lab bundle `backups/hp-lab-2026-12-24.bundle`.
