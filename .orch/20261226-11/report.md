id: 20261226-11
branch: exp/20261226-11
commit: 770dec0
format: qmx_pfor128_skip

**What it stores.** An inverted index in blocks of 128 postings. Each block has a 9-byte skip entry (last document, payload offset, value code), then the patched bit-packed values, then the document gaps in a QMX-style code: 16- or 32-byte words, each holding numbers of one width, with the widths in separate selector bytes (case + repeat count). The superblock level is that of `pfor128_skip`. "QMX-style" = written from the published idea, not checked against the author's code.

**Tests.** Gate PASS: 363 passed, 0 failed, 1 ignored (it leaves out the 65 reader tests, which run separately: 65 passed). The format has 9 unit tests of its own and its readers 3; I re-ran these 12 for this report, all pass.

**Job.** DONE, rc 0, 4 min 0 s (planned 10). Size step 125.9 s, timing step 66 s.

| geometry | total bytes | blocks= | superblocks= | bits/posting | round trip | `pfor128_skip` total |
|---|---|---|---|---|---|---|
| 32/1 | 3,725,067,325 | 2,812,235,646 | 912,831,679 | 19.8544 | yes, 0 failures | 3,530,650,162 |
| 64/1 | 3,443,254,726 | 2,812,235,646 | 631,019,080 | 18.3524 | yes, 0 failures | 3,248,837,563 |
| 128/1 | 3,239,644,457 | 2,812,235,646 | 427,408,811 | 17.2672 | yes, 0 failures | 3,045,227,294 |

**Replay at 64/1 (lab replay, kept terms only)**, 6,980 queries, 3 repeats:

| config | median us | p99 us | ns per decoded number | x dense SIMDBP | within +10 % | maxima / superblock median us | `pfor128_skip` median us |
|---|---|---|---|---|---|---|---|
| A | 876.32 | 1655.16 | 0.447 | 2.060 (of 425.30) | no | 70.41 / 805.83 | 786.97 |
| C | 359.60 | 694.15 | 0.293 | 1.381 (of 260.30) | no | 69.73 / 288.99 | 330.05 |

**How the readers find their bytes**
- All superblock maxima: only the superblock level is read; the chunk entries at its start point to each chunk's superblock numbers and maxima (the unchanged `sb_containers_simd` pass).
- One superblock: binary search for the chunk entry, test the superblock's bit, search the skip entries from the block named there, then decode that whole block and keep it; go on to the next block only if the superblock may continue.

**Findings**
- Success checks met: round trip on all 28,638 terms, reader checks pass, superblocks= equals the three required values, blocks= is the same at every S.
- Price of the gap codec against patched gaps: blocks= +194,417,163 B, plus the 11,740,764 B saved in skip entries = 206,157,927 B, about 1.10 bits per posting. At 64/1 the total is 6.0 % larger.
- Surprise: it is also slower than the patched gaps, A +11.4 % and C +9.0 % in median. So `pfor128_skip` is better on both size and time at 64/1. The cause was not measured (no profile). The two formats were timed in separate jobs; the maxima pass, same code and bytes, differs by 2 to 3 us between them.
- Against `s16_pfor128_skip` (task 20261226-10; 3,186,750,194 B, A 1169.26 / C 455.57 us) it is 8.0 % larger and, as the hypothesis said, faster: A -25 %, C -21 %.
- All sizes and both medians are inside the predicted ranges; sizes are below the central estimates (64/1: 3.44 against 3.53 GB), times above them (A 876 against 800, C 360 against 335 us).
- Second round not earned: 64/1 is 357,988,811 B above the 3,085,265,915 B limit. Nothing is unfinished.
