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

## Decisions
