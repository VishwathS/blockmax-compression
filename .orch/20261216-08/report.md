id: 20261216-08
branch: dryrun/20261216-08
commit: 996eca3
format: pairs

The unchanged baseline stores block postings and superblock maxima separately.
Each list starts with a 4-byte count. Each nonzero entry uses a 4-byte position and a 1-byte value.

The release test gate passed (`nice -n 10 cargo test --release --offline`), including doctests.

The job timed out after 180 seconds (60 seconds expected, 180 seconds allowed).
The orchestrator stopped the process group during the dry run's 240-second test sleep.
The timeout tells us nothing about encoding speed.

No measured rows were available. The requested geometry was --sb 64.
summary.json was empty and the benchmark wrote no results.tsv rows.
Total bytes, bits per posting, and benchmark round trip remain unmeasured.
