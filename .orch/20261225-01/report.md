id: 20261225-01
branch: exp/20261225-01
commit: 6cd6104
format: optpfd_pfor32_sbd

### What it stores
`bic_pfor32_sbd` with one change: document positions use OptPFD instead of binary interpolative coding.
`blocks` holds a u32 posting count, then per 128 postings the block's last document (as a gap), the payload
length, and the gaps between the other documents, packed at one bit width with larger gaps as exceptions.
Block values and the superblock level are unchanged. Superblock positions are derived from the documents.

### Tests
Unit-test gate: PASS (gate log: 276 passed, 0 failed, 1 ignored). The format's own tests cover empty and
one-posting lists, block boundaries, dense runs and large gaps, random lists, identical `blocks` across S,
superblocks and value bytes equal to `bic_pfor32_sbd`, and a corrupted gap changing the decode.

### Job
DONE, rc 0, 9 min 0 s (benchmark wall 505.7 s). 28,638 terms, 8,841,823 docs, 1,500,950,638 postings.

### Measured rows (no term dictionary or directory counted)
| geometry | total bytes | block bytes | superblock bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 2,877,103,829 | 2,434,429,873 | 442,673,956 | 15.3348 | yes |
| 64/1 | 2,770,092,678 | 2,434,429,873 | 335,662,805 | 14.7645 | yes |
| 128/1 | 2,681,961,628 | 2,434,429,873 | 247,531,755 | 14.2947 | yes |

### Against the task
- Cost of OptPFD positions: `blocks` is 155,343,334 B (155.3 MB, 0.828 bits/posting) larger than
  `bic_pfor32_sbd` (2,279,086,539), the same at every S. This is under the 190 MB "interesting" limit.
- Adding that to the estimated 5.04 bits for interpolative positions gives about 5.87 bits (predicted 6.0,
  range 5.6 to 6.6). `blocks` is inside the predicted range (2,384 to 2,572 MB), slightly below its 2,459 centre.
- Success checks met: round trip on all terms, superblocks exactly as predicted, `blocks` identical at every S.
- Totals vs `bic_pfor32_sbd_res` (bare best): larger by 308.4 / 237.0 / 181.3 MB at S = 32 / 64 / 128.
- Totals vs `pef`: smaller by 467.5 / 382.1 / 320.4 MB (`pef` differs in more than positions).
- Totals vs dense `simdbp` (39.19 / 37.49 / 36.44 GB): far smaller.

### Surprises and unfinished
- The benchmark took 505.7 s against 162.7 s for `bic_pfor32_sbd`. This is close to the planned 8 minutes.
  The task expected encoder width search to cost time, but the cause was not measured.
- Read speed was not measured, so these rows say nothing about whether OptPFD positions decode faster.
