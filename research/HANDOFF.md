# HANDOFF

Three sections. The planner writes only `## Task` and `## Decision`; the coder's report is copied into `## Report`
by the orchestrator (the coder never edits this file). The orchestrator reads the `key: value` lines exactly as
shown, so keep them at the start of a line. When a new task starts, the orchestrator copies this whole file to
`handoffs/<task id>.md` first.

## Task
id: 20261215-03
expected_minutes: 1
hard_limit_minutes: 3
geometry: 64/1

DRY RUN task: it only tests the orchestrator, not a research question.

1. Question: does the plan, code, benchmark and report cycle run end to end?
2. Hypothesis and mechanism: a comment-only edit changes no bytes of output, so the benchmark result equals the existing `pairs` reference.
3. Prediction: total_bytes and bits_per_posting identical to the `pairs` reference; roundtrip_all_terms = true.
4. Change: add one comment line at the top of src/bs1/formats/pairs.rs (no behaviour change). Fixed: everything else, including the frozen `bs1_bench` and the `Bs1Format` interface.
5. Measurement: `bs1_bench --format pairs` at 64/1, size and round trip; baseline is the `pairs` reference format; decode_proxy_ns = NA.
6. Success: build, tests and benchmark pass and a results.tsv row is written. Failure: any of these fails. Stop: after one run.
7. Run time: expected 1 minute, hard limit 3 minutes.

Format name to register: pairs (already registered; do not add a new format).

## Report
id: none

(no report yet)

## Decision
id: none
decision: none
reason: none
