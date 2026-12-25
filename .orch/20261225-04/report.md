id: 20261225-04
branch: exp/20261225-04
commit: d412d5d
format: bic_pfor32_sbp_res_dir

**What it stores.** The document level is the same as in `bic_pfor32_sbd_res_dir`. For a non-empty term, the
superblock level holds a u32 length, then the baseline's superblock bytes unchanged, then the list of occupied
superblock numbers in binary interpolative coding. Superblock maxima can now be read without the document level.

**Tests.** Unit-test gate PASS, including the 3 new tests (`empty_and_single`, `many_occupied_superblocks`,
`dense_and_sparse`). They cover `decode_superblocks` with `enc.blocks` empty and `read_superblock` on the
recovered old bytes.

**Job.** DONE, rc 0, 4 min 0 s (228.8 s in the benchmark; 8 min planned).
28,638 terms, 8,841,823 docs, 1,500,950,638 postings. Term dictionary not counted.

| geometry | total bytes | blocks= | superblocks= | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 2,966,907,376 | 2,313,889,579 | 653,017,797 | 15.8135 | yes |
| 64/1 | 2,863,819,563 | 2,385,327,571 | 478,491,992 | 15.2640 | yes |
| 128/1 | 2,781,849,487 | 2,440,957,992 | 340,891,495 | 14.8271 | yes |

**Against the baseline (20261224-03).** `blocks=` is exactly equal. `superblocks=` grows by 203.1 / 137.3 / 89.3 MB
at S = 32 / 64 / 128 (includes the u32 per non-empty term, at most 0.11 MB).
- Per occupied superblock that is about 3.5 / 3.2 / 2.8 bits. The counts (462 / 348 / 255 million) are the task's
  estimates, not measured here.
- Lab Elias-Fano spent 241.9 / 163.9 / 107.3 MB on these numbers, so this is 16-17 % smaller, in line with the
  predicted 202 / 138 / 92 MB.

**Other rows (totals).**
- `sb_containers`: this format is smaller by 834.1 / 591.8 / 417.8 MB.
- `pef`: smaller by 377.7 / 288.4 / 220.5 MB.
- dense `simdbp`: about 13 times smaller.

**Against the task's criteria.** Success: all terms round trip, `blocks=` is exact, and the total is below
`sb_containers` at every S. The totals are within 4 MB of the predicted 2,966 / 2,865 / 2,785 MB.

**Limits and notes.**
- There is no directory over the new superblock positions, so they are read from the term's start.
- Read cost was not measured.
- `decode_blocks` copies both byte vectors before calling the baseline. This does not change sizes, but it would
  matter if this decoder were timed.
- As instructed, the rank field was kept and the directory was not tuned.
- Nothing is unfinished.
