# HANDOFF

Three sections, written by the orchestrator (orch/run_night.sh) and the planner. `## Queue` holds up to
2 task blocks, each headed `### Task <id>`, written by the planner in one task turn and run in order by the
coder. The coder's reports are copied into `## Reports` (`### Report <id>`) by the orchestrator. In one review turn
the planner writes one `### Decision <id>` block per reviewed task into `## Decisions`. The orchestrator reads the
`key: value` lines exactly as shown, so keep them at the start of a line. Before a new queue is written, the
orchestrator copies this whole file to `handoffs/<id>.md` for every task of the old queue.

## Queue

### Task 20261216-08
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

### Task 20261216-09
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

## Reports

## Decisions
