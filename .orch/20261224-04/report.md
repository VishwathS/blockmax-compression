id: 20261224-04
branch: exp/20261224-04
commit: d29fc66
format: clip64_bic_pfor32_sbd

### What it stores
Each term's list is cut at value 64 and written as two lists, each with BIC positions and patched 32-value chunks:
- a 4-byte length of the first list;
- the first list: every posting, with value min(v, 64) - 1;
- the second list: only the postings with v > 64, with value v - 65.
The superblock level is the same as in `bic_pfor32_sbd`.

### Tests
Unit-test gate: PASS (242 passed, 0 failed, 1 ignored). This includes the 5 tests of the new format: empty list and
values around the cut, second list empty or full, random postings, corrupted second-list value, contradicting lists.

### Job
DONE, rc 0, 4 min 0 s for the whole job (bs1_bench itself: 189.0 s). 28,638 terms, 8,841,823 docs,
1,500,950,638 postings.

### Measured rows
| geometry | total bytes | block bytes | superblock bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 3,120,686,858 | 2,678,012,902 | 442,673,956 | 16.6331 | yes |
| 64/1 | 3,013,675,707 | 2,678,012,902 | 335,662,805 | 16.0628 | yes |
| 128/1 | 2,925,544,657 | 2,678,012,902 | 247,531,755 | 15.5930 | yes |

### Against the earlier runs
- vs `bic_pfor32_sbd` (20261216-05): **398,926,363 B larger** at every geometry (+14.7 % at 32/1, +15.3 % at 64/1,
  +15.8 % at 128/1). Cutting at 64 does not save space, so the size-success bar (2 % smaller) is not met.
- vs `sb_high_nibble` (20261215-07, a different position code): smaller by 118.6 MB (32/1), 100.2 MB (64/1) and
  95.2 MB (128/1).
- Dense `simdbp`: not compared in this report.
- No directory is counted, so do not compare with formats that include one.

### Against the prediction
- The loss was expected. Block bytes are 2,678 MB (predicted 2,665, range 2,560 to 2,790).
- Total at 64/1 is 3,014 MB (predicted 3,001).
- Superblock bytes equal the predicted figures exactly, and block bytes are identical at every geometry.

### Unfinished or not checked
- The summary does not split block bytes into first/second list or positions/values, so the predicted parts and
  the 6.25 bits per first-list value bound are not checked.
- Only cutoff 64 was run, as the task asked.
