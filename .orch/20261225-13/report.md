id: 20261225-13
branch: exp/20261225-13
commit: 9d1379a
format: sb_containers_packed

### What it stores
Same as `sb_containers`: chunks of 256 superblocks; per non-empty superblock its number, maximum and posting count, and a container (position array or bitmap). Only the values change: each superblock's values are packed at the bit width of its stored maximum, in one bit stream per chunk. No width is stored.

### Tests
- Orchestrator gate: PASS. It filters out the reader tests.
- Full unfiltered `cargo test --release --offline`, run for this report: 335 passed, 0 failed, 1 ignored (opt-in stress test). Includes this format's 4 format tests and 2 reader tests, and the shared checks in `tests/access.rs` and `tests/access_timed.rs`.

### Job
DONE, rc 0, 5 min 0 s (size step 174.2 s, timing step 67 s). Timing step: ok.

| geometry | total bytes | document level | superblock level | bits/posting | round trip | saved vs `sb_containers` | bits/value (derived) |
|---|---|---|---|---|---|---|---|
| 32/1 | 3,499,100,388 | 2,123,944,633 | 1,375,155,755 | 18.6500 | yes (0 failures) | 301,940,555 (7.9 %) | 6.39 |
| 64/1 | 3,191,096,878 | 2,212,205,796 | 978,891,082 | 17.0084 | yes (0 failures) | 264,496,502 (7.7 %) | 6.59 |
| 128/1 | 2,973,102,694 | 2,291,071,226 | 682,031,468 | 15.8465 | yes (0 failures) | 226,594,371 (7.1 %) | 6.79 |

Lab replay, kept terms only (6,980 queries, 64/1):

| config | median us | p99 us | ns/number | x dense SIMDBP | within +10 % | maxima median us | superblock median us |
|---|---|---|---|---|---|---|---|
| A | 748.44 | 1527.07 | 0.536 | 1.760 | no | 316.42 | 429.39 |
| C | 490.60 | 1034.26 | 0.474 | 1.885 | no | 315.97 | 173.52 |

### How the readers find their bytes
- All maxima: walk the chunk entries in the superblock level; each gives its chunk's numbers and maxima (the scalar `sb_containers` reader, reused).
- One superblock: binary search the chunk entry, turn counts and maxima into container offsets and value start bits once per chunk, then read one container and its k values.

### Against the task, and notes
- Superblock level equals `sb_containers` to the byte at all three geometries, so the stop condition is not hit.
- Size: slightly better than the predicted range at 32/1 and 64/1 (3,510 and 3,193 MB were the low ends), inside it at 128/1. Time: close to the predictions (A 755, C 495, superblock reads at A 430 us).
- Verdict: in between. The saving passes (at least 100 MB), but superblock reads at A take 429 us, over the 410 us limit. Against the 372 us the task quotes for `sb_containers` (an earlier build) that is +15 %, or about 22 us per 100 MB saved.
- Against `pef` (3.152 GB, 915 / 559 us, quoted in the task): about 1.2 % larger, 18 % faster at A, 12 % faster at C.
- The total misses the target as expected: the slow maxima pass was kept on purpose. `sb_containers_simd` (20261225-12) does maxima in 87 us and superblock reads at A in 238 us on plain bytes. This format with a tuned reader is untested.
- Values are unpacked one at a time, 7 per 8-byte load; the optional `pdep` was not used. Only 64/1 was timed. Nothing the task required is unfinished.
