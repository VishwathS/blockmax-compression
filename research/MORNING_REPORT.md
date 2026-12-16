# Morning report: dry run dry-20261215-2107 (2026-12-15, 21:07 to 21:14)

This was a dry run of the overnight orchestrator, not a research night. Everything below is about size and
correctness only: `decode_proxy_ns` is NA, because no query-driven access simulator exists yet. Tonight did not
even produce a size number.

## 1. Summary

We learned nothing new about compression. The current best did not change. The single task (20261215-04) was an
orchestrator test: a comment-only edit to the reference format `pairs` at 64/1. The code change, test gate
(200 passed, 0 failed), commit, push, devil's advocate and step back all ran. The benchmark was deliberately made
to sleep 240 s, so the orchestrator stopped it at its 180 s limit, as designed. So the timeout and stop path works,
but the success path (benchmark writes a results.tsv row, planner compares, merge) has still never run.
results.tsv has only its header. Every block-size-1 number in the notebook is still a size model from BS1_1/BS1_2
(63 sampled terms), not a frozen-benchmark measurement. One real problem: the planner's review turn was refused
write access, so the Decision in HANDOFF.md was never written (see part 7).

## 2. Tasks tried

| id | question | prediction | result | kept or dropped | claim status | reason |
|---|---|---|---|---|---|---|
| 20261215-04 | Does the orchestrator carry one task through code change, benchmark, report and push? | `pairs` at 64/1 byte-identical to the existing `pairs` row (0 bytes difference) | Gate PASS (200 tests). Job TIMEOUT at 180 s during the injected `--sleep-secs 240`. No results.tsv row, summary.json empty. | dropped (orchestrator default, because no valid Decision was written) | provisional | Only "the timeout path was exercised" holds. The question is unanswered. |

Devil's advocate on 20261215-04 (7 objections; answers from the review turn, which could not save them):

| # | objection | answer |
|---|---|---|
| 1 | No benchmark result, so the task question is not answered (high) | Accepted, claim downgraded to "timeout path exercised" |
| 2 | The prediction compares with a `pairs` row that does not exist (high) | Accepted: planner error. Reference rows must be produced first |
| 3 | The sleep flag was not in the task, so "timed out as intended" is the orchestrator's intent, not the task's (medium) | Accepted, downgraded |
| 4 | Block size 1 is not passed explicitly, only `--sb 64` (low) | Accepted, not checked tonight |
| 5 | Gate ran on synthetic and smoke data only (low) | Answered: no full-data correctness claim is made |
| 6 | "Comment-only" diff not verified (low) | Accepted: still an assumption |
| 7 | HANDOFF `## Report` read "none" at review time (low) | Now resolved: the orchestrator copied the report into HANDOFF.md before this report |

## 3. Method catalogue changes

None to any method's result. The step back downgraded to "provisional" every block-size-1 row in "Current best"
and the "understood" status of the 64/1 hybrid and compact-directory entries, because they are models that were
never checked in the frozen benchmark or challenged by a reviewer.

## 4. Current best per geometry, against SIMDBP (unchanged, offline size, lossless)

| geometry | best layout | total bytes | vs SIMDBP | measured by frozen bench? |
|---|---|---:|---:|---|
| 128/8 | dense/sparse hybrid, sparse groups as (position, value) pairs if 56 or fewer nonzeros, fixed directory | 2,644,480,130 | 0.216 x | no (older lab code; also latency-checked: A +0.79 %) |
| 64/1 | superblock high nibble (high 4 bits stored at the superblock, low 4 bits per document, corrections) | 2,884,345,778 | 0.077 x (SIMDBP 37.488 GB, also a model) | no, model |
| 32/1 | superblock high nibble | 2,922,388,242 | 0.075 x | no, model |
| 128/1 | superblock high nibble | 2,858,876,625 | 0.078 x | no, model |

## 5. Morning questions (each with the default already applied)

1. MORNING QUESTION (step back 2026-12-15): `parker_emails.md` is still the empty template, so everything
   attributed to Parker rests on summaries. Proposed change: paste his emails verbatim into
   `research/parker_emails.md`. Default: treat the program.md summary as correct and mark Parker claims
   "from summary".
2. MORNING QUESTION (step back 2026-12-15): proposed program.md change: "the first night runs one fair
   frozen-bench test per untested method family before any refinement". Default: yes, the planner applies that
   order (next tasks below).
3. (from part 7) The planner review turn needs write access to `bmc-exp/research/` (HANDOFF.md `## Decision`,
   NOTEBOOK.md, decisions.tsv). Default: none possible from here; until fixed, every task is auto-dropped with a
   provisional claim, which is safe but loses the review.

| option | what it means | recommendation |
|---|---|---|
| Allow Edit on `~/lsp-work/bmc-exp/research/*` for the planner | reviews get recorded | yes |
| Leave as is | every task DROPs, nothing merged | no |

## 6. Plan for the next session

0. Produce reference rows for `pairs` and `pef` at 64/1 from the base commit with the frozen `bs1_bench` and no
   sleep flag, so later tasks have a real baseline. This also tests the success path of the orchestrator.
1. `pef` at 64/1 in the frozen bench: prediction 3.152 GB within 0.5 % (answers the biggest unknown: do the
   models hold as stored bytes?).
2. Superblock high nibble as a real format at 64/1 (smallest model, 2.884 GB).
3. OptPFD positions at 64/1 (first fair test of the posting-codec family beyond PEF).
Pass block size 1 explicitly in every job command (objection 4).

## 7. What went wrong

- Usage limit: planner-task attempt 1 got a 429 at 21:07:22; the orchestrator slept 60 s and attempt 2 succeeded
  at 21:08:33. The log says this 429 was simulated by `--dry-run` to test the retry path.
- Failed run: job 20261215-04 timed out at 180 s (expected 60 s, limit 180 s). The orchestrator sent TERM to its
  own process group 83574 (members 83574, 83576), which ended after TERM; no KILL needed. This was the intended
  dry-run test. Note the coder's own job.env already carried `--sleep-secs 240`; the orchestrator replaced it with
  its fixed test job.
- Permission refusals: the planner review turn had 6 refusals (1 Bash, 5 Edit on `bmc-exp/research/` NOTEBOOK.md,
  decisions.tsv and HANDOFF.md). It wrote nothing, so the orchestrator logged "no valid 'claim:' line" and
  "no valid decision ... DROP". The step-back turn had 1 Bash refusal but wrote its notebook section. The devil's
  advocate also reported its shell was denied (could not run `git diff`). This morning-report turn had 1 Bash
  refusal while reading logs (worked around with the read-only search tool).
- Disk and load: no events. Disk free 135 GB throughout (floor 30 GB for offline jobs), load1 0.09 to 1.08,
  60 GB memory available, only vishwath logged in. Preflight: 0 failures.
- Push: `dryrun/20261215-04` and `dryrun/base-dry-20261215-2107` pushed as new branches.
