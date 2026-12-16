id: 20261216-09
expected_minutes: 1
hard_limit_minutes: 3
geometry: 64/1
Format name to register: simdbp (existing format, no new registration).
1. Question: does the orchestrator run a second queued task independently off the base branch? (DRY RUN)
2. Hypothesis and mechanism: a one-line comment cannot change behaviour, so bytes equal the 20261215-08 simdbp row.
3. Prediction: 64/1 total 37,488 MB, equal to the byte to 20261215-08; round trip yes.
4. Change: add one comment line at the top of src/bs1/formats/simdbp.rs; everything else fixed.
5. Measurement: `bs1_bench --format simdbp --sb 64`, total_bytes and roundtrip, vs results.tsv row 20261215-08.
6. Success: commit, bench and report present, bytes equal; failure: any error or byte difference; stop after one run.
7. Run time: expected 1 min, hard limit 3 min.

