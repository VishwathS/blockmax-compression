id: 20261226-07
branch: exp/20261226-07
commit: 0d390e8
format: alt_packed_sparse_skip

**What it stores.** Both levels (documents, superblock maxima) use the same layout. Ids are cut into regions of 65,536; a table has 10 bytes per nonempty region. Inside a region, crowded stretches are stored as one byte per slot (0 = absent). The other ("sparse") postings are bit-packed in chunks of 32: gaps first, then values. Each stretch header (6 bytes) holds totals since the region's start, and each chunk has a 5-byte entry (first slot, bit widths, where its bits start), so both can be binary searched.

**Tests.** Gate: PASS (174 library tests, 7 of them this format's, plus the integration tests). The gate filters out the reader tests (42 library tests, all of `tests/access.rs` and `tests/access_timed.rs`). I ran the relevant ones in this report turn: this format's 11 unit tests (4 are reader tests), `access` 8 and `access_timed` 2 all pass.

**Job.** DONE, rc 0, 4 min 0 s (size step 138.1 s, timing step 74 s).

| geometry | total bytes | document level | superblock level | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 3,656,468,046 | 2,866,908,946 | 789,559,100 | 19.4888 | yes (0 failures) |
| 64/1 | 3,444,122,376 | 2,866,908,946 | 577,213,430 | 18.3570 | yes (0 failures) |
| 128/1 | 3,275,589,577 | 2,866,908,946 | 408,680,631 | 17.4587 | yes (0 failures) |

**Replay time at 64/1 (lab replay, kept terms only; 6,980 queries)**

| config | median us | p99 us | ns/decoded number | x dense SIMDBP | within +10 % | maxima median us | superblock reads median us |
|---|---|---|---|---|---|---|---|
| A | 1025.81 | 1995.96 | 1.071 | 2.412 | no | 169.14 | 856.04 |
| C | 444.81 | 900.15 | 0.662 | 1.709 | no | 167.65 | 276.97 |

**How the readers find their bytes**
- All superblock maxima: walk the superblock level's region table; per region, unpack every chunk in order and add every dense stretch.
- One superblock: binary search the region table (last region kept), then the stretch headers, then only the chunk entries those headers allow; unpack chunks until one starts past the superblock (last chunk kept).

**Surprises and open points**
- Size is as predicted (3.444 GB at 64/1, range 3.36 to 3.58). It is 145.6 MB above `alt_dense_packed_sparse`: 125.7 MB at the document level, 19.9 MB at the superblock level.
- Time is much worse than predicted: A 1,026 us against 500 to 850, C 445 us against 220 to 380. A is above the task's 1.50 x stop line, so by its rule there is no second round of the packed variant.
- It is larger and slower than two formats already measured at 64/1: `sb_containers_nibbles_implied` (3.085 GB, 397 / 211 us) and `pfor128_skip` (3.249 GB, 787 / 330 us).
- Superblock reads are most of the time at A. The likely cause is three searches per read plus unpacking 32 postings to use a few, but this was not profiled.
- The answer hashes for A and C equal those of the two formats above, so the timed reader's answers agree with theirs.
- The timed reader unpacks with 64-bit loads and BMI2 (portable fallback), not AVX2; an AVX2 version was not tried.
- In this report turn I ran `cargo fmt` by mistake (only this file was to change). A build afterwards had nothing to recompile and no `.rs` file had a newer timestamp than this task's own, so it appears to have changed nothing; `git status` was not available to confirm.
