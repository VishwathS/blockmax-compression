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

