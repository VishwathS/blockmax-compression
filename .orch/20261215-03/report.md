id: 20261215-03
branch: dryrun/20261215-03
commit: a25c68d
format: pairs

The dry run added only a comment to the format. It stores postings and superblock maxima separately.
Each list starts with a 4-byte count, followed by a 4-byte position and a 1-byte value for each nonzero entry.

The release test gate passed with 200 tests passed, 0 failed and 1 ignored.

The 64/1 benchmark timed out after 181 seconds. The orchestrator stopped the process group.
The job requested a 240-second test sleep, longer than both the 60-second estimate and the 180-second limit.

There were no measured rows. summary.json was empty and the benchmark wrote no results.tsv rows.
Total bytes, bits per posting and the all-term round trip remain unverified for 64/1.
