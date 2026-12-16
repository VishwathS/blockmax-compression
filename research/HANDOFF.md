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

### Report 20261216-08
id: 20261216-08
branch: dryrun/20261216-08
commit: 996eca3
format: pairs

The unchanged baseline stores block postings and superblock maxima separately.
Each list starts with a 4-byte count. Each nonzero entry uses a 4-byte position and a 1-byte value.

The release test gate passed (`nice -n 10 cargo test --release --offline`), including doctests.

The job timed out after 180 seconds (60 seconds expected, 180 seconds allowed).
The orchestrator stopped the process group during the dry run's 240-second test sleep.
The timeout tells us nothing about encoding speed.

No measured rows were available. The requested geometry was --sb 64.
summary.json was empty and the benchmark wrote no results.tsv rows.
Total bytes, bits per posting, and benchmark round trip remain unmeasured.

### Report 20261216-09
id: 20261216-09
branch: dryrun/20261216-09
commit: dba0b08
format: pairs

The job selected pairs for geometry 64/1. It stores postings and superblock maxima
separately. Each list starts with a four-byte count, followed by a four-byte
position and a one-byte value for each nonzero entry.

The release test gate passed with 237 tests passed, 0 failed and 1 ignored.

The job timed out after 180 seconds (60 seconds expected). The orchestrator
stopped the process group during the 240-second test sleep requested in job.env.

There were no measured rows. summary.json was empty and the benchmark wrote
no results.tsv rows. Total bytes, bits per posting and round trip are unknown.

The task specified simdbp, which stores dense rows for occupied groups.
The only source change was a comment in simdbp.rs. The job selected a different
format, so the planned byte comparison with 20261215-08 remains unfinished.

## Decisions

### Decision 20261216-08
id: 20261216-08
decision: DROP
reason: job TIMEOUT at 180 s (dry-run sleep), no results.tsv rows; gate PASS, only the timeout path was tested
claim: provisional

### Decision 20261216-09
id: 20261216-09
decision: DROP
reason: job TIMEOUT at 180 s, no rows; job.env ran --format pairs, not the task's simdbp (task not run as specified)
claim: provisional
