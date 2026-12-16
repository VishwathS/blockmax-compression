id: 20261215-01
expected_minutes: 1
hard_limit_minutes: 3
geometry: 64/1

DRY RUN: tests the orchestrator only, no research content.

1. Question: does the orchestrator carry a trivial task from planner to coder to benchmark to report?
2. Hypothesis and mechanism: a comment-only edit cannot change encoded bytes, so results must match the `pairs` reference.
3. Prediction: size and round trip identical to the existing `pairs` rows; wall time about 1 minute.
4. Change: add one line `// Reference format: (position, value) pairs per block; see mod.rs.` at the top of src/bs1/formats/pairs.rs. Fixed: everything else, including the frozen `bs1_bench`.
5. Measurement: `bs1_bench --format pairs` at 64/1; compare bytes and correctness with the `pairs` reference.
6. Success: builds, round trip exact, size unchanged. Failure: any size change or failed round trip. Stop: after one run.
7. Run time: expected 1 minute, hard limit 3 minutes.

Format name to register: pairs (already registered; no new registration needed).

