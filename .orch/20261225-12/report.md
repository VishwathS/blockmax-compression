id: 20261225-12
branch: exp/20261225-12
commit: 356d597
format: sb_containers_simd

### What it stores
Exactly the bytes of `sb_containers`, on purpose. Superblocks are grouped in chunks of 256. A chunk lists its occupied
superblocks (a position list below 32, else a 256-bit bitmap), their maxima and their document counts. Each superblock
has a document position list or a bitmap; all values are raw single bytes. Only the reader is new.

### Tests
- Gate PASS: 310 passed, 0 failed, 1 ignored. Reader tests, run separately: 24 passed, 0 failed (`20261225-12.readers.log`).
- Five are new: same bytes as `sb_containers`; shuffle = scalar for all 256 byte patterns; chunks of 31/32/256 and short
  last chunks; full and empty terms; saturation. sb 32, 64 and 128 are covered.

### Job: DONE, rc 0, 2 min 0 s
| geometry | total bytes | block bytes | superblock bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 64/1 | 3455593380 | 2476702298 | 978891082 | 18.4182 | yes (0 failures) |

Replay time (lab replay, kept terms only), per query:
| config | median us | p99 us | ns/decoded number | x dense SIMDBP | within +10 % | maxima us | superblocks us |
|---|---|---|---|---|---|---|---|
| A | 325.52 | 664.73 | 0.266 | 0.765 | yes | 87.25 | 237.65 |
| C | 180.51 | 374.30 | 0.189 | 0.693 | yes | 86.47 | 92.84 |

### How the readers find their bytes
- All maxima: walk the 11-byte chunk entries in order; each gives the offset of its chunk's numbers, then maxima.
- One superblock: binary search for the chunk entry, sum the chunk's counts into offsets once, then rank gives container and values.
- Vectorised (AVX2): maxima of bitmap chunks, values of bitmap superblocks, count sums. Scalar: position lists, entry search.

### Surprises and limits
- Much faster than predicted (A 460, C 260 us). The task quotes 695 / 468 us for the scalar reader: 2.1x and 2.6x faster.
  So the scalar reader, not the layout, missed the target. The gain was not split between the three vectorised loops.
- Stop checks pass: same size as `sb_containers` to the byte; the A and C replay hashes equal those of tasks 09, 10 and 11.
- 196,878,074 B smaller than `t56sb_containers` (465.31 / 245.47 us), and faster. That format's superblock reads (370 us at A)
  are close to our old scalar ones (372 us), so a SIMD reader might speed it up too; not tested.
- Load was 2.5 to 3.1 during the replay (1.7 to 1.9 noted for tasks 09 to 11); the repeats still agree within 0.6 %.
- Report turn: I ran `cargo fmt` by mistake (this turn may only write this file). It changed no source file.
- Unfinished: nothing in the task. Only 64/1 was measured.
