id: 20261226-06
branch: exp/20261226-06
commit: b43ee47
format: sb_containers_res_simd

### What it stores
Exactly the bytes of `sb_containers_res`, on purpose; only the timed document reader is new (AVX2 and BMI2 instead of scalar).
Superblock level: per chunk of 256 superblocks, the occupied superblock numbers, their maxima and their document counts.
Document level: per superblock a container (one offset byte per document, or a bitmap from S/8 documents on), then a 4-bit
width per superblock with 2 or more documents, then the residuals (superblock maximum - value) at that width.

### Tests and job
- Main gate: PASS, 330 passed, 0 failed, 1 ignored (opt-in stress test). It skips the reader tests by design.
- Reader tests, run separately (`20261226-06.readers.log`): 41 passed, 0 failed (31 unit, frozen checks 8 + 2). Five are new; they check the fast and scalar paths against the postings.
- Job: DONE, rc 0, 2 min 1 s. Timing step: ok.

### Size (summary.json; all 28,638 terms, 1,500,950,638 postings)
| geometry | total bytes | blocks bytes | superblocks bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 64/1 | 3122937041 | 2144045959 | 978891082 | 16.6451 | yes, 0 failures |

### Replay time at 64/1 (lab replay, kept terms only)
| config | median us/query | p99 us/query | ns per decoded number | x dense SIMDBP | within +10 % | maxima / document reads, median us |
|---|---|---|---|---|---|---|
| A | 435.67 | 901.12 | 0.315 | 1.024 | yes | 89.42 / 344.43 |
| C | 236.57 | 507.74 | 0.230 | 0.909 | yes | 88.57 / 146.19 |

### How the readers find their bytes
- All superblock maxima: walks the chunk entries to each chunk's numbers and maxima; the `sb_containers_simd` pass, called unchanged.
- One superblock: binary search for the chunk entry; one pass over the chunk's counts and widths gives each container's offset and first residual bit; then reads that container and its residuals.

### Against the task
- Success bar met (at most 1.10 x at A and C). Size equals `sb_containers_res` to the byte; replay hashes equal those of the other layouts. Both medians and both document-read times are inside the predicted ranges.
- Against `sb_containers_res` (636.77 / 320.90 us): median 32 % lower at A, 26 % at C; document reads 37 % lower at both. So at this size the scalar reader, not the layout, caused the miss.
- Against `sb_containers_nibbles` (3.201 GB, 396.19 / 209.66 us): 2.4 % smaller, but 10 % (A) and 13 % (C) slower.
- Different from the task's suggestion: bitmap superblocks place residuals with `pdep` directly, not with the `pshufb` table. The two were not compared.
- The dense SIMDBP times (425.30 / 260.30 us) are the stored baseline, not rerun in this job. Only 64/1 was measured, as planned. Nothing unfinished.
