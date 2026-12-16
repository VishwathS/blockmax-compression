OBJECTIONS 20261216-09
1. claim: The job measures `simdbp` at 64/1 against results.tsv row 20261215-08.
   objection: The committed job.env at dba0b08 is `JOB_CMD="bs1_bench --format pairs --sb 64 --sleep-secs 240"`, while task.md in the same commit requires `bs1_bench --format simdbp --sb 64`. Even without the sleep, this job would have benchmarked the wrong format and never touched the edited file's benchmark output. The gate passed and nothing flagged the task/job mismatch. On a real night this could produce a clean-looking row credited to a task about another format. (The dry-run instruction may have forced `pairs`, but that does not make it a test of this task.)
   would settle it: Record the task as not run as specified, and show that the orchestrator compares the `--format` in job.env with the task's format (or show that only the dry-run override can cause this).
   severity: high
2. claim: Prediction "64/1 total equal to the byte to 20261215-08; round trip yes".
   objection: There is no measurement: no results.tsv rows and an empty summary.json. The reference value 37,488,350,432 B comes only from the older run and must not be restated as reproduced or confirmed on dba0b08. The prediction is also written as "37,488 MB", a rounded figure that cannot by itself support an "equal to the byte" check.
   would settle it: A completed `bs1_bench --format simdbp --sb 64` on dba0b08 with total_bytes=37488350432 and roundtrip yes. Until then, "not evaluated".
   severity: high
3. claim: The orchestrator runs a second queued task "independently off the base branch".
   objection: The evidence is partial. The diff against base contains only the simdbp.rs comment, and dba0b08 follows b77765f (the base after report 08), so 08's code change is absent. But the base had already advanced with 08's report commit, so "independent" holds for code only, not for branch state. Both jobs also ended in the same forced timeout, so no case was tested where the first task's outcome differs and could leak into the second.
   would settle it: Narrow the claim to "second branch does not contain the first task's code commit (996eca3)". For more, run a dry pair where task 1 fails the gate or produces rows and check that task 2 is unaffected.
   severity: low
4. claim: Report 20261216-09 describes the task's format and result.
   objection: The report header says `format: pairs` for a simdbp task and describes the pairs layout first. It discloses the mismatch only in its last paragraph. A digest or planner keyed on header fields could file this under the wrong family. The 237 passed / 1 ignored count does match the gate log, but it says nothing about simdbp on real data.
   would settle it: The planner's Decision states the mismatch explicitly and enters nothing into the simdbp or pairs catalogue rows from this task.
   severity: medium
