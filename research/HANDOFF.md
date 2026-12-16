# HANDOFF

Three sections. The planner writes only `## Task` and `## Decision`; the coder's report is copied into `## Report`
by the orchestrator (the coder never edits this file). The orchestrator reads the `key: value` lines exactly as
shown, so keep them at the start of a line. When a new task starts, the orchestrator copies this whole file to
`handoffs/<task id>.md` first.

## Task
id: 20261215-05
expected_minutes: 1
hard_limit_minutes: 3
geometry: 64/1

DRY RUN task (tests the orchestrator only, no research content).

Format to register: `pairs` (already registered; no new format).

1. Question: does the orchestrator carry a trivial task from handoff to benchmark to report end to end?
2. Hypothesis and mechanism: a comment-only edit cannot change encoding, so `bs1_bench` output is unchanged.
3. Prediction: size and round-trip results for `pairs` at 64/1 identical to its existing results.tsv row.
4. What changes: add one comment line at the top of `src/bs1/formats/pairs.rs`; everything else fixed.
5. Measurement: `bs1_bench --format pairs` at 64/1, compared byte for byte with the prior `pairs` row.
6. Success: build, tests and benchmark pass with identical numbers; failure: any difference; stop after one run.
7. Run time: expected 1 minute, hard limit 3 minutes.

## Report
id: none

(no report yet)

## Decision
id: none
decision: none
reason: none
