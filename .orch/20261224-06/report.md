id: 20261224-06
branch: exp/20261224-06
commit: d73eebe
format: clip128_bic_pfor32_sbd

### What it stores
- Each term's list is cut at value 128. `blocks` holds a u32 length of the first list, then two lists.
- First list: every posting, with value min(v, 128). Second list: only postings with v > 128, with the excess over 128.
- Both lists use BIC positions and patched 32-value chunks. Superblocks are the same as in `bic_pfor32_sbd`.
- Code is shared with `clip64_bic_pfor32_sbd`, with the cutoff as a parameter.

### Tests and job
- Unit-test gate: PASS. All suites passed (87 lib tests, including the new format's); 1 opt-in stress test ignored.
- Job: DONE, rc 0, 3 min 0 s (benchmark 171.9 s over 28,638 terms, 1,500,950,638 postings).

### Measured rows (excluding term dictionary; no directory counted)
| geometry | total bytes | bits/posting | round trip | blocks bytes | superblock bytes |
|---|---|---|---|---|---|
| 32/1 | 2,801,703,799 | 14.9330 | yes | 2,359,029,843 | 442,673,956 |
| 64/1 | 2,694,692,648 | 14.3626 | yes | 2,359,029,843 | 335,662,805 |
| 128/1 | 2,606,561,598 | 13.8929 | yes | 2,359,029,843 | 247,531,755 |

### Against baselines (computed from the recorded rows)
- vs `bic_pfor32_sbd`: +79,943,304 B at every S (+2.94 % / +3.06 % / +3.16 % at 32 / 64 / 128). Size criterion (2 % smaller) not met.
- vs `clip64_bic_pfor32_sbd`: 318,983,059 B smaller at every S.
- vs `simdbp` at 64/1 (37,488,350,432 B): about 13.9 times smaller.
- Net loss per posting above the cutoff: 11.15 bits (79,943,304 x 8 / 57,383,123), against 9.5 bits at cutoff 64.

### Against the prediction
- superblocks: exactly as predicted. blocks: identical at every S, 2,359 MB, inside the 2,309 to 2,400 range but
  12 MB above the 2,347 MB point estimate. Totals are likewise about 12 MB above the predicted 2,790 / 2,683 / 2,595 MB.

### Surprising or unfinished
- The loss shrank by about 4.0 times (319 + 80 = 399 MB at cutoff 64, 80 MB at 128), less than the predicted 6 times,
  because the loss per duplicated posting rose from 9.5 to 11.15 bits (about 17 % higher).
- So a fixed cost per duplicated position does not fully explain it. The cause was not measured (positions vs values
  were not split out). Two cutoffs do not establish a curve.
- The posting count above 128 (57,383,123) is the task's figure from the value histogram, not recounted here.
