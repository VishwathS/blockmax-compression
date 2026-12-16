# Morning report: dry run dry-20261215-1954 (2026-12-15)

Session: DRY RUN of the overnight orchestrator, started 19:54:05, budget 1 h, stopped at 19:58:59 because the
dry run was complete (one cycle). One task: 20261215-02.

## 1. Summary

The orchestrator works end to end. One trivial task (a comment-only edit to the `pairs` reference format) went
through every step: planner task, coder implementation, test gate, frozen benchmark job, coder report, planner
review, merge and push. Nothing was learned about compression, and the current best did not change. The single
result row is on smoke4, a 4-term test file, not on research data. As for every offline run, the result covers
size and correctness only: `decode_proxy_ns` is NA, so there is no speed number of any kind.

## 2. Tasks tried

| id | question | prediction | result | kept or dropped | reason |
|---|---|---|---|---|---|
| 20261215-02 | Does the orchestrator carry a trivial task from planner to coder to benchmark to report? | `pairs` at 64/1 gives the same total bytes as an unmodified build, full round trip | 792 bytes, 44.94 bits per posting, round trip on all 4 terms (0 failures); gate PASS (200 tests passed, 0 failed, 1 ignored); job rc 0 | KEEP (merged into `dryrun/base-dry-20261215-1954`) | Pipeline works; byte count matches the layout arithmetic |

How the 792 bytes check out. The `pairs` format stores each list as a 4-byte count, then 5 bytes (4-byte position
and 1-byte value) per nonzero entry:

- block level: 4 terms x 4 bytes + 141 postings x 5 bytes = 16 + 705 = 721 bytes
- superblock level: 4 x 4 + 11 x 5 = 16 + 55 = 71 bytes
- total: 721 + 71 = 792 bytes; 792 x 8 / 141 postings = 44.94 bits per posting

One caveat on the prediction: there is no separate row from an unmodified build to compare against. The
"unchanged" claim rests on the arithmetic above matching exactly, which is enough for a comment-only edit.

## 3. Method catalogue changes

None. The dry run touched no method family. The notebook session log got its dry-run entries.

## 4. Current best per geometry, against SIMDBP

Unchanged. Every number here comes from earlier size models or hp-lab runs, not from the frozen benchmark.

| geometry | best layout | total size | vs SIMDBP | source |
|---|---|---:|---:|---|
| 128/8 | dense/sparse hybrid T56 + fixed directory | 2.644 GB | 0.216 x | C2 (also latency-confirmed) |
| 64/1 | superblock high nibble | 2.884 GB | 0.077 x | BS1_1 size model, needs a real format |
| 32/1 | superblock high nibble | 2.922 GB | 0.075 x | BS1_1 size model |
| 128/1 | superblock high nibble | 2.859 GB | 0.078 x | BS1_1 size model |

Here "superblock high nibble" means: store the high 4 bits of each value once per superblock, the low 4 bits per
document, and a correction wherever a document's high 4 bits differ from the superblock's.

## 5. Morning questions

| question | default already applied |
|---|---|
| Is the orchestrator ready for a real night? | Yes, planned as the next session. Nothing found in the dry run needs a fix first. |
| The task said "expected 1 minute", but the dry-run job sleeps 120 s, so it always runs over the expected time (still under the 3-minute limit). Change the fixed test job or the task text? | No change; it only affects dry runs and it exercised the check-in path. |

## 6. Plan for the next session

1. `pef` (partitioned Elias-Fano, positions split into partitions, one byte per value) at 32/1, 64/1 and 128/1 on the
   full data. Prediction: within 0.5 % of the model's 3.344 / 3.152 / 3.002 GB, slightly above because the stored
   row header is 12 bytes instead of 4. This checks that the frozen bench and the size models agree before any
   new format is judged against them.
2. Superblock high nibble as a real format at 64/1. Prediction: close to the 2.884 GB model.
3. Then breadth: residuals against the superblock max as a real format, and per-term choice between PEF and a
   group layout.

## 7. What went wrong

| time | event | what happened |
|---|---|---|
| 19:54:05 | usage/rate limit (planner task, attempt 1) | API 429, simulated by `--dry-run` to test the retry path. Slept 60 s; attempt 2 at 19:55:05 succeeded. |
| 19:56:06 to 19:58:06 | job ran past its expected time | Expected 1 min, ran 2 min 0 s (the 120 s test sleep); stayed under the 3 min limit, exit code 0, no kill. |
| morning report | permission refusal | Shell commands were refused for the planner while writing this report (non-interactive mode). The report was built with file reading tools only; no workaround was attempted. |

No failed runs, no timeouts, no gate failures. Disk and load stayed fine all session: disk free went from 176 GB
to 171 GB (floor 30 GB), load1 between 0.54 and 0.97, about 60 GB memory available. Preflight passed with 0
failures. Push of `dryrun/20261215-02` and `dryrun/base-dry-20261215-1954` succeeded.
