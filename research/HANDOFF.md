# HANDOFF

Three sections. The planner writes only `## Task` and `## Decision`; the coder's report is copied into `## Report`
by the orchestrator (the coder never edits this file). The orchestrator reads the `key: value` lines exactly as
shown, so keep them at the start of a line. When a new task starts, the orchestrator copies this whole file to
`handoffs/<task id>.md` first.

## Task
id: 20261215-04
expected_minutes: 1
hard_limit_minutes: 3
geometry: 64/1

DRY RUN task: it tests the orchestrator only, not a research idea.

Format to register: `pairs` (already registered; do not add a new format).

1. Question: does the orchestrator carry one task through code change, benchmark, report and push?
2. Hypothesis and mechanism: a comment-only edit leaves the bytes unchanged, so the benchmark output matches the existing `pairs` reference.
3. Prediction: size and round-trip results identical to the existing `pairs` row in results.tsv (0 bytes difference); decode_proxy_ns NA.
4. Changes: add one comment line at the top of src/bs1/formats/pairs.rs. Fixed: all other code, the benchmark, data, geometry 64/1.
5. Measurement: `bs1_bench --format pairs` at 64/1; compare total bytes against the existing `pairs` reference row.
6. Success: build passes, round trip exact, bytes identical. Failure: any byte difference or build/test failure. Stop: after one run.
7. Run time: expected 1 minute, hard limit 3 minutes.

## Report
id: none

(no report yet)

## Decision
id: none
decision: none
reason: none
