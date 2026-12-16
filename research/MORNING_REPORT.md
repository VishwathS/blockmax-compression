# Morning report: dry run dry-20261215-1959 (2026-12-15, 19:59 to 20:05)

## 1. Summary

This was a dry run of the overnight loop, not a research night. One task ran (20261215-03), and it was only a test of
the orchestrator: a comment added to the `pairs` reference format, with a job that was rigged to sleep 240 seconds
against a 180-second limit. Every step of the cycle ran in order: planner task, coder edit, test gate, job, timeout,
coder report, planner review, commit and push. The timeout path stopped the job's own process group cleanly with TERM.
Nothing was learned about compression and the current best did not change. No rows were added to results.tsv. All
numbers in this project's overnight loop are size and correctness only for now: `decode_proxy_ns` is NA until a
query-driven access simulator exists.

## 2. Tasks tried

| id | question | prediction | result | kept or dropped | reason |
|---|---|---|---|---|---|
| 20261215-03 | Does the plan, code, benchmark and report cycle run end to end? (dry run, 64/1, `pairs`) | Output bytes identical to the `pairs` reference; round trip on all terms true | Gate passed (200 tests passed, 0 failed, 1 ignored). Job timed out at 181 s as intended; stopped with TERM. No results rows | DROP | No rows, so the round trip is unverified. Expected for this test; the timeout and stop path worked |

## 3. Method catalogue changes

None. The dry run touched no format logic. The catalogue in NOTEBOOK.md is unchanged.

## 4. Current best per geometry, against SIMDBP

Unchanged from the notebook. Sizes are offline, lossless; none of the block size 1 rows have been measured by the
frozen benchmark yet.

| geometry | best layout | total bytes | vs SIMDBP | source |
|---|---|---:|---:|---|
| 128/8 | dense/sparse hybrid, groups with 56 or fewer nonzeros stored as (position, value) pairs, fixed directory | 2.644 GB | 0.216 x | C2, also confirmed in search latency |
| 64/1 | superblock high nibble (high 4 bits stored once per superblock, low 4 bits per document, plus corrections) | 2.884 GB | 0.077 x | BS1_1 size model, not a real format yet |
| 32/1 | superblock high nibble | 2.922 GB | 0.075 x | BS1_1 size model |
| 128/1 | superblock high nibble | 2.859 GB | 0.078 x | BS1_1 size model |

## 5. Morning questions

| question | default already applied | your call |
|---|---|---|
| Is the orchestrator ready for a real night? | Yes as far as this run shows: preflight, gate, timeout stop, review, push all worked | Start the first real night when you want |
| The dry run pushed two branches (`dryrun/20261215-03`, `dryrun/base-dry-20261215-1959`). Keep them? | Left in place (I never delete) | Delete by hand if you don't want them on GitHub |
| The planner review was refused one read-only shell command (grep and sed on NOTEBOOK.md). Allow such reads? | Worked around nothing; the review used other read tools and finished | Optional: allow read-only grep/sed in the planner's settings |

## 6. Plan for the next session

First real night, breadth first, size and correctness only:
1. Run the `pef` reference format through the frozen benchmark at 32/1, 64/1 and 128/1 on the full data. Prediction:
   within 0.5 % of the model sizes 3.344 / 3.152 / 3.002 GB. This checks that the BS1_1 size models hold as real formats.
2. Build the superblock high nibble as a real format at 64/1. Prediction: about 2.88 to 2.95 GB (model 2.884 GB plus
   serialized headers).
3. If time allows, residuals against the superblock max as a real format (model 3.141 GB at 64/1).

## 7. What went wrong

| time | event | what happened | action |
|---|---|---|---|
| 19:59:51 | usage/rate limit wait | Planner task attempt 1 got a 429 rate limit error, simulated by `--dry-run` to test the retry path | Orchestrator slept 60 s and retried; attempt 2 succeeded at 20:01:03 |
| 20:01:39 | job substitution | The coder's job.env asked for `--sleep-secs 240`; the dry run used its fixed test job instead (same command) | As designed |
| 20:04:41 | failed run (timeout) | Job 20261215-03 ran 181 s against a 180 s limit (expected 60 s) | TERM sent to its own process group 77875 (members 77875, 77877); group ended after TERM, no KILL needed |
| 20:05:04 to 20:05:18 | permission refusal | Planner review: one Bash call (grep and sed to show NOTEBOOK.md structure) was refused | Not worked around; review completed with other read tools |
| whole night | disk and load | No events. Disk free went from 169 GB to 163 GB (floor 30 GB); load1 at most 1.13; MemAvailable 59 to 60 GB; other user on the machine: parker | None needed |

Preflight passed with 0 failures (frozen file checksums, clean checkout and worktree, tools present). The push of both
dry-run branches succeeded.
