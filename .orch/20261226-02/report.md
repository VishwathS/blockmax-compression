id: 20261226-02
branch: exp/20261226-02
commit: 14ab971
format: sb_containers_nibbles

### What it stores
- Superblock level: as in `sb_containers` (superblock numbers, maxima and document counts per chunk of 256 superblocks); only the offsets into the document level differ.
- Document level, per chunk: the containers (which documents), then the low 4 bits of every value, two per byte, then one bit stream with the high bits of every value.
- High bits take 0 to 4 bits each: the width of (superblock maximum >> 4). That width is not stored; it follows from the maximum.

### Tests and job
- Unit-test gate: PASS. It skips the reader tests, which run separately: all passed (21 lib, 8 access, 2 access_timed), including this reader's 4 (fast path against scalar path, all widths and counts).
- Job: DONE, rc 0, 4 min 0 s. Timing step: ok.

### Size (bp_spladev3, 28638 terms, 1500950638 postings, 0 round-trip failures)
| geometry | total bytes | blocks | superblocks | bits/posting | round trip | against sb_containers_packed |
|---|---|---|---|---|---|---|
| 32/1 | 3513942563 | 2138786808 | 1375155755 | 18.7292 | yes | +14.8 MB (+0.42 %) |
| 64/1 | 3200525081 | 2221633999 | 978891082 | 17.0587 | yes | +9.4 MB (+0.30 %) |
| 128/1 | 2978921836 | 2296890368 | 682031468 | 15.8775 | yes | +5.8 MB (+0.20 %) |

### Replay time at 64/1 (lab replay, kept terms only)
| config | median us/query | p99 us/query | ns per decoded number | x dense SIMDBP | within +10 % |
|---|---|---|---|---|---|
| A | 396.19 | 799.91 | 0.284 | 0.932 | yes |
| C | 209.66 | 434.62 | 0.203 | 0.805 | yes |

### How the readers find their bytes
- All superblock maxima: walks the chunk entries of the superblock level only, using the existing `sb_containers_simd` maxima reader.
- One superblock: binary search for the chunk entry, running sums over the chunk's counts and maxima (once per chunk) give the container, low-half and high-half positions, then only those three pieces are read.

### Notes
- Every success criterion in the task is met: superblock bytes equal the three expected values, 64/1 is under 3.215 GB, both ratios are under 1.10. Size and both medians are inside the predicted ranges.
- Against `sb_containers_simd` at 64/1 (3455593380 B, 325.52 / 180.51 us): 255 MB (7.4 %) smaller, but 22 % slower on A and 16 % slower on C.
- The gain over `sb_containers_packed` (748.44 / 490.60 us) mixes layout and reader effort: packed has only a scalar reader. About 229 us of it, on both A and C, is the maxima part, whose bytes have the same layout in both formats. No fast reader for packed exists, so this run does not show that the split itself is faster.
- The timed fast path needs AVX2, BMI2 and POPCNT; the scalar fallback gives the same answers in the tests but was not timed.
- Replay timing covers 64/1 only; 32/1 and 128/1 were not timed. Nothing in the task is left unfinished.
