id: 20261226-12
branch: exp/20261226-12
commit: 79b17fd
format: mask_tree_nibbles

**Result: "partial" by the task's criteria.** 64/1 is below 3.024 GB and round trips, but the replay is slower than 1.10 x dense SIMDBP at both A and C.

### What it stores
- Positions at both levels are one tree of 8-way bit masks; only occupied children are stored. No superblock numbers, document counts or position lists.
- `superblocks`: per occupied chunk of 512 superblocks, an 11-byte entry (chunk number, top mask, two offsets), two mask levels, then the maxima as plain bytes.
- `blocks`: per chunk, a 2-byte length, one root mask per superblock, one leaf mask per occupied run of 8 documents, the low 4 bits of the values, then the high bits at the width of the superblock's maximum. A superblock with one document stores no value (it is the maximum).

### Tests and job
- Gate: PASS (0 failures; 1 opt-in stress test ignored). It skips the reader tests, which ran separately and also passed (64 lib, 8 `access`, 2 `access_timed`; `20261226-12.readers.log`).
- Job: DONE, rc 0, 7 min 0 s. Size step 317.2 s, timing step 53 s.

### Size (summary.json; 1,500,950,638 postings)
| geometry | total bytes | blocks | superblocks | bits/posting | round trip | vs `sb_containers_nibbles_implied` |
|---|---|---|---|---|---|---|
| 32/1 | 2,881,354,759 | 2,066,874,546 | 814,480,213 | 15.3575 | yes, 0 failures | -13.8 % |
| 64/1 | 2,828,507,763 | 2,258,281,557 | 570,226,206 | 15.0758 | yes, 0 failures | -8.3 % |
| 128/1 | 2,880,282,618 | 2,488,727,279 | 391,555,339 | 15.3518 | yes, 0 failures | -0.8 % |

### Replay time at 64/1 (lab replay, kept terms only; answer hashes correct)
| config | median us | p99 us | ns/number | x dense SIMDBP | within +10 % | maxima us | superblock reads us |
|---|---|---|---|---|---|---|---|
| A | 553.86 | 1104.48 | 0.391 | 1.302 | no | 112.55 | 440.25 |
| C | 298.82 | 601.60 | 0.282 | 1.148 | no | 112.09 | 185.15 |

### How the readers find their bytes
- All maxima: walk the chunk entries, expand the masks to superblock numbers, pair them with the maxima that follow; never touches `blocks`.
- One superblock: binary search the chunk entry, test its bit, then sum leaves, stored values and high bits over the occupied superblocks before it (running sums kept in the cursor).

### Surprises and open points
- Sizes and medians are all inside the predicted ranges. Superblock level minus maxima at 64/1 is 222.4 MB (arithmetic; about 221 MB predicted). At 64/1 it is also 1.2 % smaller than `bic_pfor32_sbp_res_dir`.
- Against `sb_containers_nibbles_implied` (timed in an earlier run: 397.27 / 210.54 us) it is 1.39 x at A and 1.42 x at C. Superblock reads add most: +131 us at A, +62 us at C; maxima add about 25 us at each.
- Likely cause, not profiled: the running-sum loop takes one scalar step per occupied superblock skipped. Sampled counts were out of scope and could be priced in a later task.
- Differs from the task: sums advance to the superblock being read instead of being computed for the whole chunk on entry. No fields moved.
- Root and leaf mask bytes at 64/1 (1,117,327,189 B) are the task's arithmetic, not measured separately on the real data.
