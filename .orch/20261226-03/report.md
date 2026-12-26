id: 20261226-03
branch: exp/20261226-03
commit: b61175f
format: bp128_skip

### What it stores
An ordinary compressed inverted index. Each term's postings are cut into blocks of 128. A block holds the document gaps (minus 1),
then the values, each part bit-packed at the width of its largest item. Each block has a 10-byte skip entry: last document,
payload offset, two widths. Superblock level: that of `sb_containers` without the count bytes (superblock numbers and maxima in
chunks of 256 superblocks); each chunk entry also names the first posting block that reaches into the chunk.

### Tests and job
- Main gate: PASS, 321 passed, 0 failed, 1 ignored (opt-in stress test). It skips the reader tests by design.
- Reader tests, run separately (`20261226-03.readers.log`): 30 passed, 0 failed, including the frozen checks (8 + 2).
- Job: DONE, rc 0, 3 min 0 s. Timing step: ok.

### Size (summary.json; all 28,638 terms, 1,500,950,638 postings)
| geometry | total bytes | blocks bytes | superblocks bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 3926821600 | 3013989921 | 912831679 | 20.9298 | yes, 0 failures |
| 64/1 | 3645009001 | 3013989921 | 631019080 | 19.4277 | yes, 0 failures |
| 128/1 | 3441398732 | 3013989921 | 427408811 | 18.3425 | yes, 0 failures |

### Replay time at 64/1 (lab replay, kept terms only)
| config | median us/query | p99 us/query | ns per decoded number | x dense SIMDBP | within +10 % |
|---|---|---|---|---|---|
| A | 708.21 | 1350.83 | 0.361 | 1.665 | no |
| C | 304.96 | 597.90 | 0.249 | 1.172 | no |

### How the readers find their bytes
- All superblock maxima: walks the chunk entries to each chunk's numbers and maxima; the `sb_containers_simd` pass, called unchanged.
- One superblock: chunk entry and occupied bit (empty stops here), then a skip-entry search from the chunk's first block; decodes that whole block, keeps it for the next read, and goes on to the next block if the superblock may continue.

### Against the task
- Success conditions met: round trip, reader checks, `blocks=` equal at every S. All sizes are 3-4 % below the point predictions; 64/1 and both times are inside the predicted ranges, A near its slow end (708 of 480-760 us).
- Second-round bar not met: 64/1 is 3.645 GB (bar: under 3.456 GB, or at most 1.10 x at both configs under 3.8 GB).
- Against `sb_containers_simd` (64/1, earlier run): 5.5 % larger, and 2.18 x (A) and 1.69 x (C) its median time.
- The time is in the superblock reads: median 637.17 us (A) and 234.51 us (C), against 70.33 and 69.62 us for the maxima.
- Known cost: a superblock running past a block's last document decodes the next block even if none of its postings are there; how often was not measured.
- Unfinished: nothing in the task. Only 64/1 was timed, as planned.
