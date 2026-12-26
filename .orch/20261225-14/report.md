id: 20261225-14
branch: exp/20261225-14
commit: 8fde934
format: mix5_t56_sbc

**Stores:** each term in one of two existing layouts. The 1,432 terms (5 %) that held-in queries use most are stored as `t56_fdir` (fast, large);
all others as `sb_containers` (small). One tag byte at the end of `superblocks` names the layout; an empty term has no bytes and no tag. Only the
cut-off differs from `mix1_t56_sbc` (287 terms).

**Tests:** main gate PASS (312 passed, 0 failed, 1 stress test ignored). It skips the reader tests, which ran separately: 21 passed, 0 failed.
New tests: the cut-off at rank 1431/1432, the round trip on both sides, and both readers on both sides (sb 32, 64, 128).

**Job:** DONE, rc 0, 3 min 0 s (planned 10); size step 127.6 s, timing step 44 s.

| geometry | total bytes | blocks | superblocks | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 4,169,306,878 | 2,858,190,497 | 1,311,116,381 | 22.2222 | yes, 0 failures |
| 64/1 | 3,825,660,654 | 2,892,953,883 | 932,706,771 | 20.3906 | yes, 0 failures |
| 128/1 | 3,569,424,585 | 2,920,436,315 | 648,988,270 | 19.0249 | yes, 0 failures |

**Replay at 64/1 (lab replay, kept terms only).** "Maxima" and "documents" are the medians of the two parts.

| config | median us | p99 us | ns/number | x dense SIMDBP | within +10 % | maxima us | documents us |
|---|---|---|---|---|---|---|---|
| A | 432.93 | 866.60 | 0.354 | 1.018 | yes | 137.35 | 290.26 |
| C | 253.23 | 541.62 | 0.297 | 0.973 | yes | 136.50 | 113.10 |

**How the readers find their bytes** (both read the tag first, then run that layout's own reader):
- Every superblock maximum: `t56_fdir` walks its 100-byte records and their groups; `sb_containers` walks its chunk entries and the maxima in each chunk body.
- Documents of one superblock: `t56_fdir` goes to one fixed-position record, then one group; `sb_containers` to a chunk entry, the counts, then one container.

**Against earlier rows (64/1; A / C medians)**
- `t56sb_containers` (3.652 GB, 465 / 245 us): this mix is 4.7 % larger, 7.0 % faster at A, 3.2 % slower at C.
- `mix1_t56_sbc` (3.562 GB, 549 / 349 us): 7.4 % larger, 21 % faster at A, 27 % faster at C.
- `t56_bitmap` (4.529 GB, 357 / 195 us): 15.5 % smaller, but 21 % slower at A and 30 % slower at C.

**Result:** the task's success criteria are met (below 1.04 x at A and C, under 4.0 GB). Size and both times fall inside the predicted ranges; both
times are slightly above the point guesses (416 / 245 us). `t56sb_containers` is smaller and also within +10 %, but at A only just (1.094 x).

**Caveats:** the replay uses all dev queries, including the held-in ones that chose the busy terms, so its times are slightly favourable; no
held-out-only time was measured. Timing exists only at 64/1. Nothing else surprising or unfinished.
