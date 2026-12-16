# Morning report: night dry-20261216-1145 (DRY RUN)

Written 2026-12-16 by the planner at the end of the session. Stop reason: dry run complete.
Session: 2026-12-16 11:45:49 to 11:56:30, budget 1 h (stop at 12:45:49), base branch `dryrun/base-dry-20261216-1145`
(off `explore/bs1`). Sources: `logs/orch/dry-20261216-1145/` (digest, night.log, status_trail.log), `research/HANDOFF.md`,
`research/decisions.tsv`, `research/results.tsv`, `NOTEBOOK.md` (open questions, step back, session log).

The previous report (real night 20261215-2219, 12 tasks) is kept unchanged in
`research/morning/MORNING_REPORT.20261216-1135.md`. Read that one for the research results.

**Everything in this project so far is size and correctness only.** `decode_proxy_ns` is NA in every row, so no number
here says anything about speed. Tonight did not even produce size numbers.

## 1. Summary

This was a test of the overnight orchestrator, not research. Two tasks were queued, each a one-line comment in an
existing format. Both passed the build and test gate (237 passed, 0 failed, 1 ignored). Both jobs were then stopped at
the 3-minute limit by design: the dry run adds a 240-second sleep to check the timeout path. So no results.tsv rows were
written and nothing was learned about compression. The current best did not change: at 64/1 it is still
`bic_pfor32_sbd_res`, 2,533,138,152 B (bare, no access aid, provisional). One orchestrator gap was found. Task
20261216-09 asked for `simdbp`, but the job ran `--format pairs`, and nothing flagged it (morning question 19). The
success path (summary.json parsed, row appended, branch merged) was not exercised, so it is still untested.

## 2. Tasks tried

| id | question | prediction | result | decision | claim | one-line reason |
|---|---|---|---|---|---|---|
| 20261216-08 | Does the orchestrator run a trivial task end to end (branch, commit, bench, report)? | round trip yes, any `pairs` size accepted (no earlier row) | gate PASS; job TIMEOUT at 180 s (expected 60 s), process group stopped cleanly after TERM; no rows, empty summary.json | DROP | provisional | only the timeout path ran, by design; prediction not evaluated |
| 20261216-09 | Does a second queued task run independently off the base branch? | 64/1 total equal to the 20261215-08 `simdbp` row (37,488 MB) to the byte | gate PASS; job TIMEOUT at 180 s; no rows; **job ran `pairs`, not `simdbp`** | DROP | provisional | task not run as specified; not a reproduction of the simdbp bytes |

Claim status comes from the review's answers to the devil's advocate (Challenges 20261216-08 and -09 in NOTEBOOK.md):
for 08, 1 answered and 2 downgraded; for 09, 1 answered and 3 downgraded. The surviving claims are narrow: "the timeout
path works" and "dba0b08's diff against the base holds only the simdbp.rs comment". Isolation when the first task fails
or writes rows is untested.

Both jobs also ran on the smoke CIFF (`tests/data/bs1_smoke.ciff`, dataset `smoke4`), not on bp_spladev3. So even a
successful run would not have produced a comparable row.

HELD FOR REVIEW: none. NOT RUN: none. Both queued tasks ran and were reviewed, so nothing carries over to the next night
from this queue. The three tasks planned at the step back (below, part 6) have not been queued yet. They go first next
night.

## 3. Method catalogue changes

None. No new format was registered tonight. Both tasks only added a comment to an existing format (`pairs`,
`simdbp`), both were dropped, and neither branch was merged. The catalogue, the claim statuses and
`reports/next_update.md` are unchanged.

For reference, random access to one superblock's window in the formats that matter for part 4:
- `bic_pfor32_sbd_res`: no. To read superblock j's maximum, a reader first decodes the term's block positions to find j's
  rank. No directory bytes exist, so none are counted.
- `bic_pfor32_sbd_dir`: yes, bounded. Any single read takes one binary search, at most one 128-posting block decode, at
  most 4 chunk header bytes and at most 7 width nibbles. Its directory bytes are counted in the total.
- `t56_bitmap`: yes. A per-group bitmap with rank counts plus offsets and kinds, counted in the total.
- `pef`: yes, through its partition headers, counted.

## 4. Current best per geometry, against SIMDBP

Unchanged since 20261216-07. All measured by the frozen bench on bp_spladev3 in BP order, lossless, size only, all
claims provisional. "Dense SIMDBP" is Parker's format laid out as one dense row per term per level (20261215-08:
39.190 / 37.488 / 36.440 GB). It is not the layout behind his ~5.5-6 GB estimate for 64/1 (question 9).

Bare (no access aid counted; a read of one superblock needs a decode of earlier positions):

| geometry | layout | total bytes | vs dense SIMDBP | vs pef | row |
|---|---|---:|---:|---:|---|
| 32/1 | bic_pfor32_sbd_res | 2,568,711,311 | 0.0655 x | -775.9 MB (-23.2 %) | 20261216-07 |
| 64/1 | bic_pfor32_sbd_res | 2,533,138,152 | 0.0676 x | -619.1 MB (-19.6 %) | 20261216-07 |
| 128/1 | bic_pfor32_sbd_res | 2,500,637,523 | 0.0686 x | -501.7 MB (-16.7 %) | 20261216-07 |

With random access (directory bytes counted in the total):

| geometry | layout | total bytes | vs dense SIMDBP | vs pef | row |
|---|---|---:|---:|---:|---|
| 32/1 | bic_pfor32_sbd_dir | 2,916,895,091 | 0.0744 x | -428 MB | 20261216-06 |
| 64/1 | bic_pfor32_sbd_dir | 2,808,095,860 | 0.0749 x | -344 MB | 20261216-06 |
| 128/1 | bic_pfor32_sbd_dir | 2,718,507,618 | 0.0746 x | -284 MB | 20261216-06 |

Estimated, not measured: the residual values of `_res` combined with the `_dir` directory would be about 2,763.8 /
2,726.5 / 2,692.6 MB. Arithmetic: the bare `_res` total plus the measured directory bytes, 188 MB at the block level plus
4-7 MB at the superblock level. That assumes the directory fields do not depend on what the value bits mean.

## 5. Morning questions (each with the default already applied)

| # | question | proposed program.md change | default applied |
|---|---|---|---|
| 8 | program.md asks for reference rows for both `pairs` and `pef`, but each job runs one format. | none | `pef` was run as the reference; the `pairs` row is skipped (a sanity format at about 5 bytes per posting, never a candidate). |
| 9 | Which layout does Parker's ~5.5-6 GB estimate for 64/1 assume (hybrid groups with his directory)? | none (it is a question for Parker, through you) | report "vs dense SIMDBP (measured)" and, beside it, "vs T56 + fdir hybrid (model, 6.939 GB)". |
| 10 | Step back 2026-12-15. (a) program.md's reference row "superblock high nibble 2.884 GB" is wrong: the model left out the low halves of superblock maxima; the measured value is 3.114 GB (20261215-07). (b) Dense SIMDBP is a weak reference at block size 1. | (a) replace 2.884 GB with the measured 3.114 GB; (b) add a measured compressed inverted index row (same CIFF, a standard codec) as a second reference. | lead with "vs dense SIMDBP (measured)", always give "vs pef" beside it, treat 2.884 GB as superseded, quote the ~1.5-2 GB inverted index as unverified. |
| 11 | Step back 2026-12-16. The recent gains all leave a rank or offset aid uncounted, so the best is a lower bound, not a layout. | any format whose reads need a rank or an offset (derived superblock positions, chunk widths, residuals) must count a sampled access aid, or report two totals, "bare" and "with aid". | the next task touching these formats adds a counted aid; "Current best" carries "no access aid counted". Task 20261216-06 did this once (+193 MB at 64/1). |
| 12 | The alternating dense/sparse preprint (arXiv 2611.28555) is not in the repo. Could you put a copy or its key layout in research/? | none | family 6 waits. |
| 14 | Step back 2026-12-16. Component sizes (positions, values, headers, padding) are estimated by subtraction, because summary.json has only block and superblock bytes. | allow a format to write its own counters file, which the bench does not check (the bench stays frozen). | keep estimating by subtraction, label every split "estimated", quote only blocks= and superblocks= as measured. |
| 18 | Step back 2026-12-16. One stack has had eight refinement rounds while OptPFD, Simple16/8b and VarintG8IU have no frozen-bench row at block size 1. | count refinements per stack, not per family; freeze the BIC/PFOR stack until there is (a) one fast block codec for positions, (b) an order-0 entropy coder for values as a lower-bound reference, and (c) a measured T56 + fused directory row. | no further refinement of the BIC/PFOR stack; the next tasks come from (a)-(c). |
| 19 | Dry run review 2026-12-16. Task 20261216-09 asked for `simdbp`, the job ran `--format pairs`, and neither the gate nor the report header caught it. | the orchestrator checks that job.env's `--format` equals the task's "Format name to register" before running; the dry run also tests the success path once (no sleep, a row appended and parsed). | treat any row whose format differs from its task as not run; check this field by hand in every review until the orchestrator does it. |

A note on 19: the night log says that for both tasks the coder's job.env already read
`bs1_bench --format pairs --sb 64 --sleep-secs 240`, and the orchestrator then used its fixed dry-run test job, which
also runs `pairs`. So the mismatch probably comes from the dry-run template, not from the coder misreading the task.
That cause is a guess, not established. Either way, the format check is needed before a real night.

No program.md guard events tonight (no turn changed program.md).

## 6. Plan for the next session

1. Before the next real night (your call, outside the loop): fix question 19 in `orch/run_night.sh`. Then do one short
   dry run on the success path: no sleep, a row appended and parsed, the right format. That path has never run under the
   orchestrator.
2. Then the three tasks from the step back, in this order. They were planned at the previous step back and are
   unchanged. Each covers a family with no fair test at block size 1 (question 18 default):
   - OptPFD on document gaps for block positions, with `bic_pfor32_sbd_res` values. It prices BIC's size edge against
     a fast block codec.
   - Per-term static canonical Huffman for values, as an order-0 entropy reference. Values are about 1.25 of the
     2.53 GB at 64/1 (estimated).
   - A measured T56 + fused directory row (Parker's hybrid with occupancy shared between levels).
3. Still blocked: read cost (question 7) needs the supervised access simulator. It remains the biggest unknown about
   whether any of the small layouts is usable.

## 7. What went wrong

| kind | when | what | what was done |
|---|---|---|---|
| failed run (deliberate) | 11:46:47-11:49:48 | job 20261216-08 TIMEOUT at 180 s (expected 60 s). TERM sent to its own process group 134859 (members 134859, 134861), which ended after TERM; no KILL needed | coder report written, task DROPPED |
| failed run (deliberate) | 11:50:51-11:53:51 | job 20261216-09 TIMEOUT at 180 s. TERM to process group 137511 (members 137511, 137513), ended after TERM | coder report written, task DROPPED |
| task not run as specified | 11:50:49 | 20261216-09 ran `--format pairs` instead of `simdbp` | morning question 19 |
| usage-limit wait | 11:54:44-11:55:44 | planner-review hit a usage/rate limit (rc 1) | review held 1 minute, then succeeded on retry |
| idle period | 11:54:44-11:55:44 | nothing queued for the coder while the review waited | none needed |
| permission refusals | none | | |
| planner runs | | 4 of 20 used: task 1, devil's advocate 1, review 1, step back 1 (the morning turn is exempt) | |
| disk | whole night | 134 GB free at every check. That is above the orchestrator's 30 GB floor but below the 150 GB floor of the other job scripts, so those scripts would refuse to start | nothing written beyond KBs; worth knowing before any non-orchestrator job |
| load and memory | whole night | load1 0.05-1.15, MemAvailable 60 GB, users parker and vishwath | no waits needed |

The session ended at 11:56:30 with 49 minutes of budget left, because the dry run was complete, not because it ran out
of time. Branches `dryrun/20261216-08`, `dryrun/20261216-09` and `dryrun/base-dry-20261216-1145` were pushed by the
orchestrator. They hold no results worth keeping, so you can delete them by hand whenever you like.
