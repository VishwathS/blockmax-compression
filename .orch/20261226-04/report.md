id: 20261226-04
branch: exp/20261226-04
commit: cd966d1
format: sb_containers_nibbles_implied

**What it stores.** The same as `sb_containers_nibbles`, except that a superblock with one document stores no value: that value is the superblock maximum, which the superblock level already has. The superblock level differs only in its offsets into the document level. The document level has, per chunk of 256 superblocks: all containers (which documents are present), then the low 4 bits of each stored value, then the high bits at 0 to 4 bits each, depending on the superblock maximum.

**Tests.** Gate PASS. The gate log leaves out the reader tests; they ran separately (`20261226-04.readers.log`) and all passed: 30 reader unit tests, including this reader's 4, and the 10 frozen reader checks. The format's own 3 unit tests passed in the gate.

**Job.** DONE, rc 0, 4 min 0 s. Size step 192.3 s, timing step ok (44 s).

### Size (all 28,638 terms, 1,500,950,638 postings)
| geometry | total bytes | blocks= | superblocks= | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 3,344,233,318 | 1,969,077,563 | 1,375,155,755 | 17.8246 | yes |
| 64/1 | 3,085,265,915 | 2,106,374,833 | 978,891,082 | 16.4443 | yes |
| 128/1 | 2,903,358,809 | 2,221,327,341 | 682,031,468 | 15.4748 | yes |

- Smaller than `sb_containers_nibbles` by 169,709,245 / 115,259,166 / 75,563,027 B (4.83 / 3.60 / 2.54 %).
- Smaller than `sb_containers_res` by 41,024,444 / 37,671,126 / 32,770,701 B.

### Replay at 64/1 (lab replay, kept terms only; 6,980 queries, 3 repeats)
| config | median us | p99 us | ns per decoded number | dense SIMDBP median us | x dense SIMDBP | within +10 % | maxima / superblock median us |
|---|---|---|---|---|---|---|---|
| A | 397.27 | 801.15 | 0.285 | 425.30 | 0.934 | yes | 87.18 / 309.04 |
| C | 210.54 | 439.33 | 0.204 | 260.30 | 0.809 | yes | 86.36 / 123.16 |

`sb_containers_nibbles` had medians 396.19 (A) and 209.66 (C), so this is 0.3 % and 0.4 % slower, measured in separate runs.

### How the readers find their bytes
- All superblock maxima: reads only the superblock level, with the existing `sb_containers` (counting) and `sb_containers_simd` (timed) code.
- One superblock: binary search for the chunk entry; running sums over its counts and maxima then give the container and the low and high bits. For one document it reads one container byte and takes the maximum as the value.

### Surprises and open points
- All success criteria in the task are met: round trips, reader checks, `superblocks=` bytes, both time ratios, and at least 2 % saved at 64/1. Sizes and medians are inside the predicted ranges.
- Skipping the values of single documents gave no measurable speedup; document reads were slightly slower than the parent's (309.04 against 306.69 us at A, 123.16 against 121.59 at C). The cause was not measured.
- It is smaller than `sb_containers_res` at all three geometries, so residuals show no size gain in this comparison. The two also differ in the 4-bit split, so this is not a clean test of residuals.
- Not measured: the number of one-document superblocks, and replay time at 32/1 and 128/1.
- Outside the gate, the implementation turn saw `parses_and_rejects` in `examples/codec_lab.rs` fail (its expected codec list lacks `SimdBp256`). That file was not touched, and the failure is still open.
