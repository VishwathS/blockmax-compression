# HANDOFF

Three sections, written by the orchestrator (orch/run_night.sh) and the planner. `## Queue` holds up to
2 task blocks, each headed `### Task <id>`, written by the planner in one task turn and run in order by the
coder. The coder's reports are copied into `## Reports` (`### Report <id>`) by the orchestrator. In one review turn
the planner writes one `### Decision <id>` block per reviewed task into `## Decisions`. The orchestrator reads the
`key: value` lines exactly as shown, so keep them at the start of a line. Before a new queue is written, the
orchestrator copies this whole file to `handoffs/<id>.md` for every task of the old queue.

## Queue

### Task 20261225-07
id: 20261225-07
expected_minutes: 1
hard_limit_minutes: 3
geometry: 64/1

Format name: `pairs` (already registered; do not add a format). DRY RUN: this only tests the orchestrator.
1. Question: does the loop carry a no-behaviour change to `pairs` from the queue to a result or a recorded failure?
2. Hypothesis and mechanism: a comment changes no code, so the encoded bytes cannot change.
3. Prediction: size 0 bytes different from before the edit; full CIFF at 64/1 would be about 9.2 GB (estimated, 5 bytes per entry at both levels). Replay time: no value (median us at 64/1 A and x dense SIMDBP both NA), because `pairs` has no reader file.
4. Change: add a one-line comment at the top of `src/bs1/formats/pairs.rs`. Everything else stays fixed; do not write a reader.
   Reads, for reference: all maxima = scan the superblock list from its 4-byte count; one superblock = binary search the fixed 5-byte entries of the block list.
5. Measurement and baseline: the frozen job (size, round trip, then replay where a reader exists), against `pairs` before the edit.
6. Success: the orchestrator records the outcome, whatever it is. Failure: it hangs or loses the task. Stop: at the hard limit. A timeout or missing timing row is not a research result.
7. Run time: 1 minute expected, 3 minutes hard limit.

### Task 20261225-08
id: 20261225-08
expected_minutes: 1
hard_limit_minutes: 3
geometry: 64/1

Format name: `simdbp` (already registered; do not add a format). DRY RUN: this only tests the orchestrator.
1. Question: does the loop carry a no-behaviour change to `simdbp` through size, round trip and timing replay?
2. Hypothesis and mechanism: a comment changes no code, so bytes and replay time cannot change beyond noise.
3. Prediction: size 0 bytes different from before the edit (full CIFF at 64/1: 37.488 GB, measured 20261215-08). Replay median at 64/1 A: about 439 us on the full data (SIM2), 1.00 x dense SIMDBP; smoke data will give other absolute times.
4. Change: add a one-line comment at the top of `src/bs1/formats/simdbp.rs`. Everything else stays fixed, including the frozen reader `src/access/readers/simdbp.rs`.
   Reads, already written: both sum the row's 4-bit group widths into offsets; all maxima then unpacks the superblock row, one superblock unpacks only the 256-value group that holds it.
5. Measurement and baseline: the frozen job (size, round trip, replay at 64/1, A and C), against `simdbp` before the edit.
6. Success: round trip yes, same bytes, `vs_simdbp` about 1.00. Failure: any byte differs. Stop: at the hard limit.
7. Run time: 1 minute expected, 3 minutes hard limit.

## Reports

### Report 20261225-07
id: 20261225-07
branch: dryrun/20261225-07
commit: 3cbe13b
format: pairs

**What it stores:** both levels (document maxima and superblock maxima) as a 4-byte count, then one 5-byte entry per nonzero value: a 4-byte position and a 1-byte value. This is the existing reference format. The task (a dry run of the loop) only adds a comment line at the top of `src/bs1/formats/pairs.rs`.

**Tests:** unit-test gate PASS. The log shows 297 passed, 0 failed, 1 ignored (opt-in stress test) and 10 filtered out (8 in `tests/access.rs`, 2 in `tests/access_timed.rs`, so none of those ran). The frozen round-trip test over every registered format passed.

**Job:** TIMEOUT after 181 s (expected 60 s, limit 180 s); the orchestrator stopped the process group.
- Cause: `job.env` has `JOB_CMD="bs1_bench --format pairs --sb 64 --sleep-secs 240"`. The job log shows the 240 s sleep starting in step 1 (size and round trip), so it could not finish within 180 s.

**Measured rows:** none. `summary.json` exists but is empty (the benchmark creates it before the sleep), and no results.tsv rows were written.

| geometry | total bytes | bits per posting | round trip on full data |
|---|---|---|---|
| 64/1 | not measured | not measured | not run |

**Replay (lab replay, kept terms only):** timing failed: not reached, because step 1 timed out. No timing.tsv rows, so no median, p99, ns per decoded number or x dense SIMDBP for config A or C. `pairs` also has no reader file, so no replay time was expected.

**Readers:** none exists for `pairs`. The task describes how they would find their bytes:
- All superblock maxima: scan the superblock list, starting from its 4-byte count.
- One superblock's documents: binary search the fixed 5-byte entries of the block list.

**Surprising or unfinished**
- `--sleep-secs` is not asked for in `task.md`. AGENTS.md rule 5 allows only `--format` and `--sb` in `JOB_CMD`, yet the job ran with it. Please check whether the flag was planted on purpose to test the timeout, and whether the orchestrator should reject it.
- The task's predictions (encoded size unchanged, about 9.2 GB at 64/1) are untested. The timeout is not a research result.
- The empty `summary.json` remains in `results/orch/20261225-07/`. `bs1_bench` refuses to overwrite it, so a rerun needs a new output path or the file removed by hand.

### Report 20261225-08
id: 20261225-08
branch: dryrun/20261225-08
commit: a31994a
format: simdbp

DRY RUN of the orchestrator. The change is a comment at the top of `src/bs1/formats/simdbp.rs`; no new format.

What it stores: two dense SIMDBP-256 rows per term, one impact per document and one maximum per superblock.
Each group of 256 values is packed at the bit width of its largest value, with 4-bit group widths in headers.

Tests: unit-test gate PASS (release). Library 126 passed; `bs1_formats` round trip 2 passed; all other targets that
ran passed (1 stress test ignored). `tests/access.rs` (8) and `tests/access_timed.rs` (2) were filtered out in the
gate log, so reader tests did not run there.

Job: DONE, rc 0, 0 min 10 s. Data: smoke4 (4 terms, 520 docs, 141 postings).

| geometry | total bytes | block bytes | superblock bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 64/1 | 2400 | 1344 | 1056 | 136.1702 | yes (0 failures) |

Replay time (lab replay, kept terms only; 5 queries; timing step ok):

| config | median us/query | p99 us/query | ns per decoded number | x dense SIMDBP | within +10% |
|---|---|---|---|---|---|
| A | 0.23 | 0.34 | 0.398 | NA | NA |
| C | 0.21 | 0.36 | 0.373 | NA | NA |

How the readers (`src/access/readers/simdbp.rs`, frozen) find their bytes:
- All superblock maxima: unpacks the superblock row's 4-bit widths, sums them into offsets, unpacks every group.
- One superblock: same offset sum over the document row, then unpacks only the 256-value group that holds it.

Surprises / unfinished:
- `x dense SIMDBP` and `within +10%` are NA, so the task's success criterion `vs_simdbp` about 1.00 is not checked.
- "Same bytes as before the edit" is not checked either: I found no earlier smoke4 `simdbp` summary to compare with.
- The full-data prediction (37.488 GB, about 439 us) cannot be tested on smoke data; bits/posting and times here
  say nothing about the real index.

## Decisions

### Decision 20261225-07
id: 20261225-07
decision: DROP
reason: timing failed (not reached): job TIMEOUT after 181 s because of the sleep planted by the dry run; no size, round trip or replay time measured
claim: provisional

### Decision 20261225-08
id: 20261225-08
decision: KEEP
reason: gate PASS, job rc 0, round trip yes, timing ok, comment-only change; smoke data only (2,400 B, median 0.23 us A, 0.21 us C, x dense SIMDBP NA), so not a research result
claim: provisional
