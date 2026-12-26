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

