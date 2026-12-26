id: 20261225-09
branch: exp/20261225-09
commit: 7663abe
format: mix1_t56_sbc

**What it stores.** The 287 terms (1 %) that held-in queries use most are stored as `t56_fdir`, all others as
`sb_containers`, with each side's bytes unchanged. One tag byte at the end of a nonempty term's superblock level
names the side. Empty terms take 0 bytes.

**Tests.** Unit-test gate PASS (4 new format tests). The gate skips reader tests; they passed in a separate run
(`20261225-09.readers.log`): 2 new ones plus the 10 frozen checks. The new ones force the t56 side, which the frozen
lists never reach, and mix both sides in one query with reused states.

**Job.** DONE, rc 0, 4 min 1 s (size step 136.9 s, timing step 53 s). 1,500,950,638 postings.

| geometry | total bytes | blocks | superblocks | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 3,904,903,068 | 2,550,133,898 | 1,354,769,170 | 20.8130 | yes |
| 64/1 | 3,561,756,052 | 2,596,505,511 | 965,250,541 | 18.9840 | yes |
| 128/1 | 3,306,861,747 | 2,633,682,819 | 673,178,928 | 17.6254 | yes |

**Replay time at 64/1 (lab replay, kept terms only).**

| config | median us | p99 us | ns/number | x dense SIMDBP | within +10 % |
|---|---|---|---|---|---|
| A | 549.33 | 1158.65 | 0.457 | 1.292 | no |
| C | 348.99 | 765.86 | 0.400 | 1.341 | no |

It uses all 6,980 dev queries, including the held-in half that chose the busy terms, so it is slightly favourable.

**Readers.** Both first read the tag, then call that side's existing reader.
- All maxima: t56 walks its directory records and groups; containers walk their chunks. Superblock level only.
- One superblock: t56 computes the record from the group number; containers find the chunk, then sum counts to the container.

**Against the parents at 64/1** (parent times are the task's rounded figures, not rerun here).
- Size: 106.2 MB more than `sb_containers`, 3.0 % of the gap to `t56_fdir` (blocks +119.8 MB, superblocks -13.6 MB).
- Time: closes about 38 % (A) and 41 % (C) of the gap, or about 1.4 and 1.1 us per extra MB.
- Task success rule met (A at most 598 us, size at most 3.63 GB). The 1.10 x target is missed, as predicted.

**Surprise.** The extra size is 1.7 x the predicted 62 MB, so the total is just over the predicted range (3.49 to
3.56 GB). Not investigated. Both times are inside their predicted ranges. Nothing is unfinished.
