id: 20261224-05
branch: exp/20261224-05
commit: dfbde0e
format: alt_dense_sparse

### What it stores
In the style of method family 6 (the preprint is not in the repo; this is not its format). No bit-packing; same layout for block and superblock levels.
Each list is cut into regions of 65,536 ids, with a 10-byte table entry per nonempty region (number, body offset, two counts).
Inside a region it alternates dense stretches (one byte per id, zeros included, 6-byte header each) with sparse postings (2-byte slot, 1-byte value).
A two-state pass picks the minimum-size split of each region. An empty list is 0 bytes.

### Tests
- Unit-test gate: PASS. Log: `~/lsp-work/logs/orch/20261224-2234/20261224-05.gate.log` (library suite 73 passed, 0 failed; one test ignored in another suite).
- The format's own tests cover empty and single postings, exact byte layout, a full region, a region-boundary split, alternating dense/isolated postings, random densities 1/33/90 %, and the split pass against brute force (up to 12 postings).

### Job
DONE, rc 0, 3 min 1 s (the benchmark itself reports 121.9 s). 28,638 terms, 8,841,823 docs, 1,500,950,638 postings.

| geometry | total bytes | block bytes | superblock bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 4,670,163,093 | 3,664,442,388 | 1,005,720,705 | 24.8918 | yes |
| 64/1 | 4,385,079,719 | 3,664,442,388 | 720,637,331 | 23.3723 | yes |
| 128/1 | 4,162,415,843 | 3,664,442,388 | 497,973,455 | 22.1855 | yes |

### Against the prediction and baselines (from results.tsv)
- Success criteria met: 0 round-trip failures, block bytes identical at every S, block level 3,664 MB (predicted about 3,700, range 3,450 to 3,900; below the 4,503 MB all-sparse bound).
- Superblock at 64/1: 721 MB (predicted about 700, range 550 to 900). Total at 64/1: 4.385 GB (predicted about 4.4).
- vs `t56_bitmap` at 64/1: total 144 MB (3.2 %) smaller than 4.529 GB; block 111 MB smaller than 3,775 MB; superblock 33 MB smaller than 754 MB. Totals are also smaller at 32/1 and 128/1.
- vs `simdbp` at 64/1 (37.49 GB): about 8.5 times smaller.
- vs `bic_pfor32_sbd_dir` at 64/1 (2.808 GB): about 1.56 times larger.

### Caveats and unfinished
- The size win over `t56_bitmap` is not like-for-like: this directory only jumps to a 65,536-id region, and a reader still scans the stretch headers inside it. That is weaker than `t56_bitmap`'s lookup.
- Read cost was not measured. Totals exclude the term dictionary.
- By the task's criterion, free boundaries are worth more here than 1-byte offsets plus bit-packing; the run does not separate how much each effect contributes.
- A finer directory and compressed sparse stretches were out of scope and not added.
