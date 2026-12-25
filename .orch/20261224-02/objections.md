OBJECTIONS 20261224-02
1. claim: The prediction "simdbp 64/1 total equals the 37,488 MB row (20261215-08) to the byte" and the baseline comparison.
   objection: Nothing was measured, so the prediction is untested. The task text is also wrong in itself. It says "37,488 MB", but the notebook gives 37.488 GB, with the exact byte total in results.tsv. The task asks for equality "to the byte" against a rounded figure, which cannot be verified. The planner should quote the exact total_bytes from results.tsv row 20261215-08.
   would settle it: Name the exact byte total of row 20261215-08 in the task, and run the real job so it is compared byte for byte.
   severity: medium
2. claim: "A second queued task runs on its own branch, independent of the first."
   objection: The report itself says job.env held `bs1_bench --format pairs --sb 64 --sleep-secs 240`, not the simdbp command. Task 02's job ran the pairs format. So independence is unproven for the job step. Task 02 never ran its own format, and the results/orch/20261224-02 directory was never filled. The only independence shown is the branch, commit and gate. The two branches also share a base, so the check has no way to catch one task's edit leaking into the next. The diff shows one file each, which is mildly reassuring.
   would settle it: Check that job.env per task derives from that task's format. Check that a diff of dryrun/20261224-02 against base touches only simdbp.rs, which facts-da-1.md shows.
   severity: medium
3. claim: The comment-only edit to simdbp.rs "changes no bytes".
   objection: `src/bs1/formats/simdbp.rs` encodes through the vendored SIMDBP path, which has golden-vector tests and a byte-identity check against Parker's compress. A comment cannot change bytes, but no check shows it did not. The byte-identity open question (NOTEBOOK Q1, dense `SimdBp256::encode` on fully occupied groups) is still open, so "equal to 37,488 MB" would be equal to a model number as much as a measured one. The 20261215-08 row was said to match the BS1_1 model "to the byte". A match to the byte therefore shows only that two things agree, not that either is correct.
   would settle it: Run the real job and compare it with the 20261215-08 row, and close the Q1 unit test on real terms.
   severity: low
4. claim: The dryrun results could be reused as "pipeline works" evidence for real nights.
   objection: Both tasks share the same timeout path and neither reached the success path. The planner must not record "pipeline verified". At most it can record "gate, branch, commit and timeout-kill verified". The dry run proves nothing about whether the orchestrator's real push of `exp/*` refspecs, the results.tsv append, or the report ingestion works. The dry-run branch names (`dryrun/*`) are also separate from the `exp/*` pushes.
   would settle it: Run a dry run with a fast no-op job that writes a valid summary.json, and check the results.tsv append.
   severity: medium
