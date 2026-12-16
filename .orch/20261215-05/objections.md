OBJECTIONS 20261215-05
1. claim: Prediction "size and round-trip results for `pairs` at 64/1 identical to its existing results.tsv row" (research/HANDOFF.md:20, :22)
   objection: The baseline this prediction compares against does not exist. research/results.tsv holds only its header row, and research/NOTEBOOK.md:43-44 says the full-data rows for the `pairs` and `pef` reference formats "are not in results.tsv yet". So the task's success test (step 6, "identical numbers") could not be checked even if the job had finished. The task was planned against a missing reference, and this is a planner fault, separate from the deliberate timeout.
   would settle it: Run `bs1_bench --format pairs` at 64/1 once as a recorded baseline (commit eee67b1 or the base branch, frozen bench), append the row, and only then run the byte-for-byte comparison.
   severity: high
2. claim: Implied end-to-end validation of the orchestrator ("carry a trivial task from handoff to benchmark to report end to end", HANDOFF.md:18)
   objection: The benchmark-to-results.tsv leg was never exercised. The job log contains only "bs1_bench: --sleep-secs 240 (test aid)", summary.json is empty (0 bytes), and no rows were written. This run tested the timeout and process-group stop path plus report copying. It did not test results parsing, row appending, roundtrip_all_terms="yes" checks, or the KEEP rule. Calling this an end-to-end pass would be overstated.
   would settle it: A second dry run whose job finishes inside its limit, produces a non-empty summary.json and a results.tsv row, and has that row checked by the orchestrator against a known value.
   severity: high
3. claim: Coder report: "The reference format stores postings and superblock maxima separately. Each list starts with a 4-byte count, followed by a 4-byte position and a 1-byte value" (HANDOFF.md:32-34)
   objection: This describes the format, and no output of this run checks it. The NOTEBOOK (line 43) calls it "plain 5-byte pairs". The report does not show whether a whole-format header, per-term metadata, or the geometry are also stored, so a later byte total could still leave out header or directory bytes without anyone noticing. Nothing in this task confirms that the size counts every serialized byte.
   would settle it: Check that the bench's total_bytes is the length of the serialized buffer (stored, not computed from a formula), and check by hand on the smoke grid: total = Σ levels (4 + 5·nnz) + any headers.
   severity: medium
4. claim: "The release test gate passed... 200 tests passed, 0 failed and 1 was ignored" (HANDOFF.md:36-37)
   objection: The gate tests round trips on the smoke grid and synthetic inputs, not on the full 64/1 SPLADE data. For a comment-only diff this is harmless, but if the report is later cited as evidence that `pairs` "round-trips", the claim stretches past what was run. The 200/0/1 count is the coder's summary. The tail of the gate log shows only per-suite lines, and the orchestrator does not state the total independently.
   would settle it: The orchestrator sums the "test result:" lines in 20261215-05.gate.log itself; any full-data round-trip claim waits for a completed bs1_bench row with roundtrip_all_terms=yes.
   severity: low
5. claim: Geometry choice 64/1 for a sanity baseline (HANDOFF.md:12)
   objection: At 64/1 the only "current best" is a size MODEL (NOTEBOOK.md:39, "BS1_1 size model ... needs a real format"). If a future `pairs` row is laid next to that table, a measured number would be compared with a modelled one. `pairs` is also a sanity baseline, not SIMDBP or the current best, so even a successful result says nothing about compression.
   would settle it: In any future report on `pairs`, state that it is a sanity reference only, not compared with SIMDBP or with the model entries.
   severity: low

Checks with nothing to object to: the code diff really is comment-only (1 insertion, src/bs1/formats/pairs.rs), so it cannot change encoding; no speed claim is made (the report says the elapsed time is meaningless); no novelty or credit claim is made; the timeout is the declared dry-run sleep.
