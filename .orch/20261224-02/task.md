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

