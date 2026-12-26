id: 20261225-08
branch: dryrun/20261225-08
commit: a31994a
format: simdbp

DRY RUN of the orchestrator. The change is a comment at the top of `src/bs1/formats/simdbp.rs`; no new format.

What it stores: two dense SIMDBP-256 rows per term, one impact per document and one maximum per superblock.
Each group of 256 values is packed at the bit width of its largest value, with 4-bit group widths in headers.

Tests: unit-test gate PASS (release). Library 126 passed; `bs1_formats` round trip 2 passed; all other targets that
ran passed (1 stress test ignored). `tests/access.rs` (8) and `tests/access_timed.rs` (2) were filtered out in the
gate log, so reader tests did not run there.

Job: DONE, rc 0, 0 min 10 s. Data: smoke4 (4 terms, 520 docs, 141 postings).

| geometry | total bytes | block bytes | superblock bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 64/1 | 2400 | 1344 | 1056 | 136.1702 | yes (0 failures) |

Replay time (lab replay, kept terms only; 5 queries; timing step ok):

| config | median us/query | p99 us/query | ns per decoded number | x dense SIMDBP | within +10% |
|---|---|---|---|---|---|
| A | 0.23 | 0.34 | 0.398 | NA | NA |
| C | 0.21 | 0.36 | 0.373 | NA | NA |

How the readers (`src/access/readers/simdbp.rs`, frozen) find their bytes:
- All superblock maxima: unpacks the superblock row's 4-bit widths, sums them into offsets, unpacks every group.
- One superblock: same offset sum over the document row, then unpacks only the 256-value group that holds it.

Surprises / unfinished:
- `x dense SIMDBP` and `within +10%` are NA, so the task's success criterion `vs_simdbp` about 1.00 is not checked.
- "Same bytes as before the edit" is not checked either: I found no earlier smoke4 `simdbp` summary to compare with.
- The full-data prediction (37.488 GB, about 439 us) cannot be tested on smoke data; bits/posting and times here
  say nothing about the real index.
