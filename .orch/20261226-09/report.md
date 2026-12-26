id: 20261226-09
branch: exp/20261226-09
commit: 293aaa2
format: alt_dense_sparse_search

**What it stores.** Each list is cut into regions of 65,536 ids. Crowded stretches are stored as one plain byte per slot (0 = absent); all other postings as a plain 2-byte slot plus a 1-byte value. Nothing is packed. Both levels (documents, superblock maxima) use this layout. The only change from `alt_dense_sparse`: stretch headers hold totals since the region's start, not counts since the previous stretch, so they can be binary searched. Field widths are the same.

**Tests.** Main gate PASS (fmt, clippy, 343 tests passed, 0 failed, 1 opt-in stress test ignored). It skips reader tests by design; the separate reader gate passed too (53 passed, 0 failed).

**Job.** DONE, rc 0, 4 min 1 s (size step 121.9 s, timing step 62 s). Timing step ok.

**Size** (28,638 terms, 1,500,950,638 postings; from summary.json)

| geometry | total bytes | bits/posting | round trip |
|---|---|---|---|
| 32/1 | 4,670,163,093 | 24.8918 | yes, 0 failures |
| 64/1 | 4,385,079,719 | 23.3723 | yes, 0 failures |
| 128/1 | 4,162,415,843 | 22.1855 | yes, 0 failures |

All three equal the task's predicted bytes exactly. 64/1 is 0.117 x dense SIMDBP (37.488 GB).

**Replay time at 64/1 (lab replay, kept terms only)**, 6,980 queries, 3 repeats

| config | median us | p99 us | ns per decoded number | x dense SIMDBP | within +10 % | maxima median us | superblock-read median us |
|---|---|---|---|---|---|---|---|
| A | 785.90 | 1581.07 | 0.987 | 1.848 | no | 155.45 | 631.25 |
| C | 369.45 | 759.67 | 0.595 | 1.419 | no | 151.98 | 215.72 |

**How the readers find their bytes**
- All superblock maxima: scan the superblock level only; per region, one loop over sparse slots and values, one over the dense stretches.
- One superblock: region table (binary search, or the cursor's last region), binary search of the stretch headers, then of the sparse slots between two headers' totals.

**Surprising or unfinished**
- The speed prediction was wrong: A 500 us (range 380 to 650) and C 250 us (190 to 320) were predicted; both results are above their ranges.
- By the task's rule (A above 1.50 x), the uncompressed variant gets no second round.
- Against `t56_bitmap` (4.529 GB; 357.40 / 194.89 us), superblock reads take 2.4 x as long at A and 2.2 x at C, maxima 1.6 x. Most of the gap at A is in superblock reads.
- Cause not measured. A guess: the two searches per superblock read cost more than the plain bytes save (cache misses, unpredictable branches).
- Replay hashes match the `t56_bitmap` and `sb_containers_nibbles_implied` rows in timing.tsv. The A repeats spread 782 to 803 us, far less than the miss.
- Only 64/1 was timed; 32/1 and 128/1 have sizes only.
