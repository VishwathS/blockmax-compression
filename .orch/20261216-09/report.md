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
