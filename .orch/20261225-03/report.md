id: 20261225-03
branch: exp/20261225-03
commit: 80b773c
format: t56_fdir

### What it stores
Block and superblock levels use the same layout. Each term's row is cut into groups of 256 slots.
A group with at most 56 nonzeros is stored as (position, value) byte pairs when that is smaller,
otherwise bit-packed (same group bytes as `t56_bitmap`).
A directory holds one 100-byte record per 32 groups, empty groups included: where the record's data starts,
32 kind bytes (empty, packed width or pair count) and 32 two-byte offsets.
Each row also has a 16-byte header and 32 zero bytes at the end.

### Tests
Gate: PASS. Its log shows 277 tests passed, 0 failed, 1 ignored (the opt-in stress test).
This includes 6 `t56_fdir` tests: empty terms, group counts and a partial last group, the pair/packing thresholds,
the largest offset, decoding controlled by the records, and random lists.
They also check the row-length formula and that payload bytes equal those of `t56_bitmap`.

### Job
DONE, rc 0, 2 min 0 s (the benchmark itself reports 100.6 s; 6 min was planned).
28,638 terms, 8,841,823 docs, 1,500,950,638 postings (bp_spladev3).

### Measured rows
| geometry | total bytes | block bytes | superblock bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 7,240,997,866 | 6,172,531,606 | 1,068,466,260 | 38.5942 | yes |
| 64/1 | 6,938,570,680 | 6,172,531,606 | 766,039,074 | 36.9823 | yes |
| 128/1 | 6,707,528,068 | 6,172,531,606 | 534,996,462 | 35.7508 | yes |

### Reading the result
- All block, superblock and total bytes equal the size model's prediction in the task, to the byte.
- Against `t56_bitmap`, this is about 2.4 GB larger at every geometry (64/1: 6,938,570,680 vs 4,528,985,455 B).
  Per the task, only the directory differs.
- This is a reference row, not a candidate for best.
- The layout follows the lab's description of a fused directory. It has not been checked byte for byte against
  Parker's code, so it should not be called Parker's format.

### Not done
- No read cost or speed was measured. The decoder added here decodes whole rows; there is no single-group read function.
