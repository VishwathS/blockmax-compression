id: 20261216-08
expected_minutes: 1
hard_limit_minutes: 3
geometry: 64/1
Format name to register: pairs (existing format, no new registration).
1. Question: does the orchestrator run a trivial task end to end (branch, commit, bench, report)? (DRY RUN)
2. Hypothesis and mechanism: a one-line comment cannot change behaviour, so the bench output matches the existing format.
3. Prediction: round trip yes; bytes identical to any earlier `pairs` row (none exists yet; any value is accepted).
4. Change: add one comment line at the top of src/bs1/formats/pairs.rs; everything else fixed.
5. Measurement: `bs1_bench --format pairs --sb 64`, total_bytes and roundtrip, no baseline needed.
6. Success: commit, bench and report present; failure: any build, test or bench error; stop after one run.
7. Run time: expected 1 min, hard limit 3 min.

