id: 20261226-08
branch: exp/20261226-08
commit: db8104c
format: t56_bitmap_sizes

### What it stores
`t56_bitmap` without the 2-byte offset of each occupied group, at both levels. Kept: 16-byte header, bitmap of occupied
256-slot groups, a rank per 8 bitmap words, a 4-byte base per 32 occupied groups, one kind byte per occupied group, the same
group bytes, 32 zero bytes. The kind byte gives a group's length, so its start is the base plus the lengths before it.
`t56_bitmap.rs` was not changed.

### Tests
- Gate PASS: fmt, clippy and all non-reader tests, 0 failures. Reader tests (separate log, `20261226-08.readers.log`): 0 failures.
- 4 format tests and 5 reader tests are new. They check that each row is `t56_bitmap`'s with only the offsets cut out, 1 to 65
  occupied groups, the largest sum (31 x 128 words), and that the AVX2 and scalar sums agree.

### Job: DONE, rc 0, 3 min 0 s. Size, all 28,638 terms (excludes the term dictionary)
| geometry | total bytes | bits/posting | round trip | `t56_bitmap` bytes (20261216-02) | saved |
|---|---|---|---|---|---|
| 32/1 | 4410947299 | 23.5102 | yes, 0 failures | 4809821309 | 398874010 (8.3 %) |
| 64/1 | 4146202277 | 22.0991 | yes, 0 failures | 4528985455 | 382783178 (8.5 %) |
| 128/1 | 3931640835 | 20.9555 | yes, 0 failures | 4304809601 | 373168766 (8.7 %) |

### Replay at 64/1 (lab replay, kept terms only)
| config | median us | p99 us | ns per decoded number | x dense SIMDBP | within +10 % | `t56_bitmap` median (20261225-11) |
|---|---|---|---|---|---|---|
| A | 345.44 | 701.78 | 0.279 | 0.812 | yes | 357.40 |
| C | 182.81 | 371.76 | 0.211 | 0.702 | yes | 194.89 |

### How the readers find their bytes
- All superblock maxima: walk the bitmap's set bits in order with a running payload position, adding each length from its kind.
- One superblock: bitmap bit, rank, then base[rank / 32] + the sum of the earlier kinds' lengths in that chunk (AVX2).

### Against the task, and surprises
- All three success conditions are met: round trip, at least 300 MB saved at 64/1, and at most 1.10 x dense SIMDBP at A and C.
- Sizes match the prediction. The document level saved 361030892 B, so it has 180.5 million occupied groups (estimate: 180 million).
- Both medians are below the predicted ranges (A 350 to 410, C 190 to 225). They are 3.3 % (A) and 6.2 % (C) below `t56_bitmap`,
  but that was another build and the task ignores gaps under about 6 %: A is no finding, C is borderline. No speed-up is claimed.
- Most of the gap is in the maxima part (A 95.02 to 83.95 us, C 94.62 to 83.61 us). The running position may explain it; not tested.
- Still larger than `sb_containers_nibbles_implied` (3.085 GB), as the task expected. Nothing is unfinished.
