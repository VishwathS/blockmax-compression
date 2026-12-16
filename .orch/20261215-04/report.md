id: 20261215-04
branch: dryrun/20261215-04
commit: 0411edf
format: pairs

The unchanged reference format stores block postings and superblock maxima separately.
Each list begins with a 4-byte count, followed by a 4-byte position and a 1-byte
value for each nonzero entry.

The release test gate passed with 200 tests passed and 0 failed.

The benchmark timed out as intended. The dry run requested a 240-second sleep
with a 60-second runtime estimate. The orchestrator stopped the process group
at the 180-second limit during that sleep.

No measured rows were available. The requested superblock size was 64.
summary.json was empty and the benchmark wrote no results.tsv rows.
Total bytes, bits per posting, and the full-data round trip remain unmeasured.
