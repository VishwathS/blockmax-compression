id: 20261225-02
branch: exp/20261225-02
commit: 4fe978a
format: bic_huff_sbd
### What it stores
- Block level: the same BIC position bytes as `bic_pfor32_sbd`, then per non-empty term the largest value M, a 4-bit
  code length for each value 1..=M, and one canonical Huffman code (at most 15 bits) per posting.
- Superblock level: unchanged from `bic_pfor32_sbd`.
- A value cannot be reached without decoding the term's codes from the start. This is a yardstick, not a layout.
### Tests
- Gate PASS (orchestrator's log; not rerun in this turn): 278 passed, 0 failed, 1 ignored.
- The new unit tests pass: edge cases, length limit, Kraft equality, random lists, position prefix and superblocks
  equal to `bic_pfor32_sbd`, blocks identical for S = 32, 64, 128, flipped code bit.
### Job
DONE, rc 0; 4 min 0 s by the orchestrator (benchmark wall 196.2 s; planned 8 min). All 28,638 terms,
1,500,950,638 postings.
### Measured (summary.json); blocks = 2,212,864,138 B at every geometry
| geometry | total B | superblocks B | bits/posting | round trip |
|---|---|---|---|---|
| 32/1 | 2,655,538,094 | 442,673,956 | 14.1539 | yes |
| 64/1 | 2,548,526,943 | 335,662,805 | 13.5835 | yes |
| 128/1 | 2,460,395,893 | 247,531,755 | 13.1138 | yes |
### Against earlier rows (results.tsv)
- vs `bic_pfor32_sbd`: blocks 66.2 MB smaller = 0.353 bits per value, at every S. Superblocks are byte-exact.
- vs bare best `bic_pfor32_sbd_res` (ours minus theirs): 32/1 +86.8 MB, 64/1 +15.4 MB, 128/1 -40.2 MB.
- vs `pef`: smaller by 689.1 / 603.7 / 542.0 MB. vs dense `simdbp`: smaller by 36.53 / 34.94 / 33.98 GB.

### Reading and surprises
- The saving was less than predicted: 66 MB against about 96 MB. blocks= is still inside the predicted range
  (2,127 to 2,240 MB).
- It is above the task's 52 MB line (2 % of the 64/1 total), so by that rule packed chunks are a weak baseline for
  values, and earlier value gains should be described that way.
- Why it fell short is not known: the benchmark has no counters, so neither the per-term entropy nor the code-table
  share was measured (tables are at most 3.7 MB).
- This is an upper bound on per-term order-0 entropy (including code overhead), not a lower limit for coders that
  use context.
- At 128/1 it is below the bare best in bytes but has no single-value access, so it is not a like-for-like win.
- Nothing unfinished; no residuals or context models were tried, as the task required.
