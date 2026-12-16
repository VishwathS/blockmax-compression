id: 20261215-05
branch: dryrun/20261215-05
commit: f332470
format: pairs

The reference format stores postings and superblock maxima separately.
Each list starts with a 4-byte count, followed by a 4-byte position and
a 1-byte value for each nonzero entry. The source change was comment-only.

The release test gate passed, including tests/bs1_formats.rs.
Across all suites, 200 tests passed, 0 failed and 1 was ignored.

The 64/1 benchmark timed out after 181 s (60 s expected, 180 s limit).
The orchestrator stopped the process group during the intentional
240 s test delay. The elapsed time says nothing about encoding speed.

No measured rows were available. summary.json was empty and the benchmark
wrote no results.tsv rows. Total bytes, bits per posting and round-trip
status remain unknown for this run, so the prior 64/1 row could not be checked.
