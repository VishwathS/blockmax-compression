# HANDOFF

Three sections, written by the orchestrator (orch/run_night.sh) and the planner. `## Queue` holds up to
2 task blocks, each headed `### Task <id>`, written by the planner in one task turn and run in order by the
coder. The coder's reports are copied into `## Reports` (`### Report <id>`) by the orchestrator. In one review turn
the planner writes one `### Decision <id>` block per reviewed task into `## Decisions`. The orchestrator reads the
`key: value` lines exactly as shown, so keep them at the start of a line. Before a new queue is written, the
orchestrator copies this whole file to `handoffs/<id>.md` for every task of the old queue.

## Queue

### Task 20261224-01
id: 20261224-01
expected_minutes: 1
hard_limit_minutes: 3
geometry: 64/1
Format name: pairs (existing format, no new registration).
1. Question: does the orchestrator run one coder task end to end (DRY RUN)?
2. Hypothesis and mechanism: a comment-only edit changes no bytes, so the run only exercises the pipeline.
3. Prediction: build and tests pass; if bs1_bench runs, pairs bytes are unchanged and round trip is yes.
4. Change: add one line `// DRY RUN 20261224-01: orchestrator test, no behaviour change.` at the top of src/bs1/formats/pairs.rs; nothing else changes.
5. Measurement: cargo build and tests pass; bs1_bench --format pairs --sb 64 if the orchestrator runs it, no baseline.
6. Success: commit on its own branch and a report written; failure: build or test error; stop: hard limit 3 min.
7. Run time: expected 1 min, hard limit 3 min.

### Task 20261224-02
id: 20261224-02
expected_minutes: 1
hard_limit_minutes: 3
geometry: 64/1
Format name: simdbp (existing format, no new registration).
1. Question: does a second queued task run on its own branch, independent of the first (DRY RUN)?
2. Hypothesis and mechanism: a comment-only edit changes no bytes, so the run only exercises the pipeline.
3. Prediction: build and tests pass; if bs1_bench runs, simdbp 64/1 total equals 37,488 MB row (20261215-08) to the byte.
4. Change: add one line `// DRY RUN 20261224-02: orchestrator test, no behaviour change.` at the top of src/bs1/formats/simdbp.rs; nothing else changes.
5. Measurement: cargo build and tests pass; bs1_bench --format simdbp --sb 64 if the orchestrator runs it, baseline row 20261215-08.
6. Success: commit on its own branch and a report written; failure: build or test error; stop: hard limit 3 min.
7. Run time: expected 1 min, hard limit 3 min.

## Reports

### Report 20261224-01
id: 20261224-01
branch: dryrun/20261224-01
commit: 4ff7cd6
format: pairs

##### What the format stores
`pairs` is an existing format, and this task did not change it. The only edit was one comment line at the top of
`src/bs1/formats/pairs.rs`. That is a DRY RUN of the pipeline, so the stored bytes should be identical to before.

##### Tests
- Unit-test gate (run by the orchestrator): PASS.
  Log: /home/vishwath/lsp-work/logs/orch/dry-20261224-1757/20261224-01.gate.log
- I did not run any tests myself in this report turn. Bash was limited in this turn, and the task said to edit only this file.

##### Job outcome
- TIMEOUT after 180 s (expected 60 s, hard limit 180 s). The orchestrator stopped the process group.
- Job command (from job.env): `bs1_bench --format pairs --sb 64 --sleep-secs 240`, EXPECTED_MIN=1.
- The tail of the job log reads only: `bs1_bench: --sleep-secs 240 (test aid)`.

##### Measured rows
None. `/home/vishwath/lsp-work/results/orch/20261224-01/summary.json` exists but is empty. The benchmark wrote no
results.tsv rows. So there are no figures for geometry, total bytes, bits per posting or round trip.
The prediction "pairs bytes unchanged, round trip yes" could not be checked.

##### Surprises and unfinished work
- The `--sleep-secs 240` flag is a test aid. It is longer than the 180 s limit, so the timeout was almost certainly
  deliberate. The dry run most likely tested the orchestrator's timeout and stop path, not the benchmark itself.
  This flag is outside the AGENTS.md rule that JOB_CMD may only be `--format` plus an optional `--sb`.
- Nothing was benchmarked, so a real pairs baseline at sb 64 is still missing.
- Nothing was committed in this turn.

### Report 20261224-02
id: 20261224-02
branch: dryrun/20261224-02
commit: 975b2c4
format: simdbp (existing format, no new registration)

##### What the format stores
Nothing new. simdbp is the existing SIMD bit-packed block-max format. The only
change in this task is a one-line comment at the top of src/bs1/formats/simdbp.rs
(per task.md), so the bytes produced are meant to be identical to before.
This is a DRY RUN that tests the pipeline, not a compression experiment.

##### Tests
- Unit-test gate (orchestrator): PASS, log
  /home/vishwath/lsp-work/logs/orch/dry-20261224-1757/20261224-02.gate.log
- I did not run cargo myself in this report turn (Bash was limited here), so I add no extra test result.

##### Job outcome
- TIMEOUT after 180 s (expected 60 s, limit 180 s); the process group was stopped.
- Job log holds one line: "bs1_bench: --sleep-secs 240 (test aid)". The job slept 240 s, longer than the 180 s
  limit, so the timeout was deliberate and the orchestrator's stop logic worked as designed.
- results.tsv rows: none.

##### Measured rows
None. summary.json exists but is empty (0 bytes), because the job was stopped before it wrote results.
Prediction in task.md (simdbp 64/1 total equals the 37,488 MB row from 20261215-08) is therefore
untested: no geometry, total bytes, bits per posting or round-trip values to copy.

##### Surprises / unfinished
- job.env says `bs1_bench --format pairs --sb 64 --sleep-secs 240`, not the simdbp / `--sb 64` command that
  task.md describes. The format (pairs) differs from the task's simdbp, and `--sleep-secs` is not in the
  allowed JOB_CMD forms of AGENTS.md rule 5. It looks like the orchestrator rewrote it for the timeout test.
  I did not edit job.env in this turn.
- The byte-identical check for simdbp 64/1 was never run, so this task proves only that a second queued task
  builds, passes the gate, and has its own branch and commit; it proves nothing about the format's size.

## Decisions

### Decision 20261224-01
id: 20261224-01
decision: DROP
reason: job TIMEOUT at 180 s (dry-run --sleep-secs 240 test aid), no results.tsv rows, so no round trip; comment-only change, nothing to merge
claim: provisional

### Decision 20261224-02
id: 20261224-02
decision: DROP
reason: job TIMEOUT at 180 s (job.env ran pairs with --sleep-secs 240, not simdbp), no rows, no round trip; comment-only change, nothing to merge
claim: provisional
