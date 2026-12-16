id: 20261215-01
branch: dryrun/20261215-01
commit: 222b7c0
format: pairs

The format stores postings and superblock maxima in separate lists. Each list starts with a 4-byte count, followed by a 4-byte position and a 1-byte value for each nonzero entry.

The orchestrator's `cargo test --release --offline` gate passed.
The benchmark job finished in 10 seconds with exit code 0.

| Geometry | Total bytes | Bits per posting | Round trip |
| --- | ---: | ---: | --- |
| 64/1 | 792 | 44.9362 | Yes (0 failures) |

This dry run covered only smoke4 (4 terms, 520 documents, 141 postings). No unexpected failures or unfinished steps.
