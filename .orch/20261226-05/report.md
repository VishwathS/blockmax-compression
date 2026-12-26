id: 20261226-05
branch: exp/20261226-05
commit: c2973e6
format: pfor128_skip

### What it stores
`bp128_skip` with patched blocks. Each term's postings are cut into blocks of 128: the document gaps (minus 1), then the values. Each part is bit-packed at the width that costs the fewest bytes; the few items that do not fit are stored after it as exceptions (place and high bits). Each block has a 10-byte skip entry: last document, payload offset, and one byte per part (width, "has exceptions" bit). The superblock level is that of `bp128_skip`, byte for byte.

### Tests and job
- Main gate: PASS, 334 passed, 0 failed, 1 ignored (opt-in stress test). It skips the reader tests by design.
- Reader tests, run separately (`20261226-05.readers.log`): 39 passed, 0 failed, including the frozen checks (8 + 2).
- Job: DONE, rc 0, 3 min 0 s. Timing step: ok.

### Size (summary.json; all 28,638 terms, 1,500,950,638 postings)
| geometry | total bytes | blocks bytes | superblocks bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 3530650162 | 2617818483 | 912831679 | 18.8182 | yes, 0 failures |
| 64/1 | 3248837563 | 2617818483 | 631019080 | 17.3162 | yes, 0 failures |
| 128/1 | 3045227294 | 2617818483 | 427408811 | 16.2309 | yes, 0 failures |

### Replay time at 64/1 (lab replay, kept terms only)
| config | median us/query | p99 us/query | ns per decoded number | x dense SIMDBP | within +10 % |
|---|---|---|---|---|---|
| A | 786.97 | 1482.64 | 0.401 | 1.850 | no |
| C | 330.05 | 630.04 | 0.268 | 1.268 | no |

### How the readers find their bytes
- All superblock maxima: walks the chunk entries to each chunk's numbers and maxima; the `sb_containers_simd` pass, called unchanged.
- One superblock: chunk entry and occupied bit (empty stops here), then a skip-entry search from the chunk's first block; decodes that whole block, keeps it for the next read, and goes on to the next block if the superblock may continue.

### Against the task
- Success conditions met: round trip, reader checks, `superblocks=` equal to the three given numbers, `blocks=` equal at every S and below `bp128_skip`. Size at 64/1 and both times are inside the predicted ranges, but both times are slower than the point predictions (680 and 295 us).
- Second-round bar not met: 3.249 GB at 64/1 (bar: below 3.20 GB, or at most 1.10 x at both configs).
- Against `bp128_skip` at 64/1: 10.9 % smaller (`blocks=` 13.1 % smaller), but slower: median +11.1 % (A) and +8.2 % (C). The loss is in the superblock reads: median 713.45 us (A) and 256.67 us (C), against 637.17 and 234.51; the maxima take 73.15 and 72.19 us.
- That slowdown is not patching alone: full blocks now unpack, patch, then sum the gaps with SSE2, instead of the `bitpacking` crate's combined unpack-and-sum. The shares were not measured.
- The task assumed `bp128_skip` decodes short blocks bit by bit. It already used 8-byte loads on a padded copy; the new reader only saves the copy.
- Unfinished: nothing in the task; only 64/1 was timed, as planned. Outside the gate, the `codec_lab` example's own test failed during implementation (expects two codecs; the program always adds SimdBp256). It does not use bs1 code and was left alone.
