# HANDOFF

Three sections. The planner writes only `## Task` and `## Decision`; the coder's report is copied into `## Report`
by the orchestrator (the coder never edits this file). The orchestrator reads the `key: value` lines exactly as
shown, so keep them at the start of a line. When a new task starts, the orchestrator copies this whole file to
`handoffs/<task id>.md` first.

## Task
id: 20261215-02
expected_minutes: 1
hard_limit_minutes: 3
geometry: 64/1

DRY RUN task: tests the orchestrator only, no research content.

Format name to register: `pairs` (already registered; no new format).

1. Question: does the orchestrator carry a trivial task from planner to coder to benchmark to report end to end?
2. Hypothesis and mechanism: a comment-only edit cannot change encoding, so size and round trip stay identical.
3. Prediction: `pairs` at 64/1 gives the same total_bytes as an unmodified build; roundtrip_all_terms = yes.
4. Change: add one comment line at the very top of src/bs1/formats/pairs.rs (no behaviour change); everything else fixed.
5. Measurement: `bs1_bench --format pairs` at 64/1, total_bytes and round trip; baseline is the unmodified `pairs` format.
6. Success: build, tests and bench pass with a full round trip; failure: any build/test/round-trip error; stop after one run.
7. Run time: expected 1 minute, hard limit 3 minutes.

## Report
id: none

(no report yet)

## Decision
id: none
decision: none
reason: none
