# Morning report: dry run dry-20261215-1950 (2026-12-15, 19:50 to 19:53)

This was a DRY RUN of the overnight orchestrator. It tested the plumbing, not any compression idea. All numbers
below are size and correctness only: `decode_proxy_ns` is NA (no query-driven access simulator exists yet), so
nothing here says anything about speed.

## 1. Summary

The orchestrator carried one trivial task (20261215-01, a one-line comment added to the `pairs` reference format)
through every step: planner writes the task, coder implements, test gate, benchmark job, coder report, planner
review, merge, push. Every step succeeded, and the session stopped by design after one cycle ("dry run complete").
Nothing was learned about compression, and the current best per geometry did not change. The one number produced
(792 bytes on the 4-term smoke index) matches the `pairs` formula exactly, which shows the benchmark counts bytes
the way the format says it should. One thing to check before a real night: the job start line logged `pgid ?`
(see part 7).

## 2. Tasks tried

| id | question | prediction | result | kept or dropped | reason |
|---|---|---|---|---|---|
| 20261215-01 | Does the orchestrator carry a trivial task from planner to coder to benchmark to report? | Size and round trip identical to `pairs`; about 1 minute | Gate PASS; job rc 0 in 10 s; 792 B, 44.94 bits per posting, round trip exact (0 failures) on smoke4 | KEEP | Comment-only change; 792 B equals the formula (blocks 4x4 + 141x5 = 721, superblocks 4x4 + 11x5 = 71) |

smoke4 is a 4-term, 520-document test index with 141 postings. It is not research data, and 792 B says nothing
about size on MS MARCO.

## 3. Method catalogue changes

None. The catalogue in NOTEBOOK.md is unchanged; only the session log gained entries.

## 4. Current best per geometry, against SIMDBP

Unchanged from before the run. The block-size-1 rows are still size models, not real formats measured by the
frozen benchmark.

| geometry | best layout | total bytes | vs SIMDBP | measured by frozen bench? |
|---|---|---:|---:|---|
| 128/8 | dense/sparse hybrid, threshold 56, fixed directory | 2,644,480,130 | 0.216 x | no (earlier lab run, also latency-confirmed) |
| 64/1 | superblock high nibble | 2,884,345,778 | 0.077 x | no, size model |
| 32/1 | superblock high nibble | 2,922,388,242 | 0.075 x | no, size model |
| 128/1 | superblock high nibble | 2,858,876,625 | 0.078 x | no, size model |

## 5. Morning questions

| question | default applied | your call |
|---|---|---|
| The job start line logged `pgid ?`. The 3x-time kill rule only allows killing a process group verified by PGID and marker. Should a real night be allowed to start before this is fixed? | No change made (orchestrator scripts are not mine to edit). I recommend fixing PGID capture in `orch/run_night.sh` before the first real night, so a hung job can be stopped safely. | Fix first (recommended), or run anyway and accept that a hung job may not be killable |
| Is the dry run enough to start real research nights? | Yes, assuming the PGID point is handled | Start real nights, or do a second dry run with a job that deliberately times out to test the kill path |

## 6. Plan for the next session

1. First real task: run the `pef` reference format through the frozen benchmark on the full data at 64/1, then
   32/1 and 128/1. Prediction: within 0.5 % of the size model (3.152 / 3.344 / 3.002 GB). This checks that the
   size models used for the "current best" table hold up as real formats.
2. Then the superblock high nibble as a real format at 64/1 (prediction about 2.88 GB), since it is the smallest
   modelled layout.
3. Then a first fair test for the untested families (residuals as a real format, per-term codec choice, the
   alternating dense/sparse preprint), keeping breadth before depth.

## 7. What went wrong

From the night log (`logs/orch/dry-20261215-1950/night.log`, 25 lines):

| time | event | what happened |
|---|---|---|
| 19:50:18 | Usage/rate limit | planner-task attempt 1 returned rc 1 (usage/rate limit). The orchestrator slept 60 s and attempt 2 succeeded at 19:51:30. About 1 minute lost. |
| 19:52:11 | Job start logged `pgid ?` | The job ran and finished normally (rc 0 in 10 s), so nothing needed killing. But the process group id was not recorded, which the kill rule depends on. Raised as a morning question. |

- Failed runs: none. Gate PASS, job rc 0.
- Permission refusals: none in the log.
- Disk: 181 GB free at start, 179 GB before the job. Above the 30 GB orchestrator floor and the 150 GB general floor.
- Load: load1 2.72 at start and 2.43 before the job; 59 GB memory available both times. Users logged in: parker
  (1 session) and vishwath (3). No load or memory waits.
