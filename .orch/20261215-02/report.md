id: 20261215-02
branch: dryrun/20261215-02
commit: f4da5d0
format: pairs

The unchanged pairs format stores block postings and superblock maxima separately.
Each list starts with a 4-byte count, followed by a 4-byte position and a 1-byte value for each nonzero entry.

The offline release test gate passed with 200 tests passed, 0 failed and 1 ignored.
The benchmark completed with exit code 0 after 2 min 0 s, including a deliberate 120-second sleep.
The benchmark itself reported 0.0 s.

| Geometry | Total bytes | Bits per posting | Round trip |
| --- | ---: | ---: | --- |
| 64/1 | 792 | 44.9362 | Yes (0 failures) |

This dry run covered only smoke4 with 4 terms, 520 documents and 141 postings.
