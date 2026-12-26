id: 20261226-01
branch: exp/20261226-01
commit: 608be07
format: sb_containers_res

**What it stores.** The superblock level is that of `sb_containers` (numbers, maxima, document counts), except for the offsets into
the document level. Per chunk of 256 superblocks, the document level holds the unchanged containers (offset arrays or bitmaps), then a
4-bit width per superblock with 2+ documents, then one bit stream of (superblock maximum - value) at those widths. A superblock with
one document stores no width and no value: its value is the maximum.

**Tests.** Gate PASS (321 passed, 1 ignored). The main gate skips the 29 reader tests by design, so I reran the full
`cargo test --release --offline` for this report: 350 passed, 0 failed, 1 ignored (the opt-in stress test). That includes the format's
4 unit tests, its 2 reader tests and the frozen reader checks.

**Job.** DONE, rc 0, 5 min 0 s (10 expected). Size step 186.5 s, timing step 56 s.

| geometry | total bytes | blocks= | superblocks= | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 3385257762 | 2010102007 | 1375155755 | 18.0433 | yes (0 failures) |
| 64/1 | 3122937041 | 2144045959 | 978891082 | 16.6451 | yes (0 failures) |
| 128/1 | 2936129510 | 2254098042 | 682031468 | 15.6494 | yes (0 failures) |

**Replay at 64/1 (lab replay, kept terms only)**

| config | median us | p99 us | ns per decoded number | x dense SIMDBP | within +10 % | maxima median us | superblock median us |
|---|---|---|---|---|---|---|---|
| A | 636.77 | 1304.56 | 0.458 | 1.497 | no | 88.02 | 548.09 |
| C | 320.90 | 688.75 | 0.312 | 1.233 | no | 87.20 | 231.89 |

**How the readers find their bytes**
- All superblock maxima: superblock level only; the timed reader calls `sb_containers_simd` (AVX2), the counting one `sb_containers`.
- One superblock: binary search for the chunk entry, one pass over its counts and widths for all offsets, then one container and its bits.

**Against the task's criteria** (baseline figures are the ones quoted in the task)
- Size win, narrowly: 64/1 is 3.123 GB against the 3.13 GB limit, about 2.1 % under `sb_containers_packed` (3.191 GB). All three totals
  are inside the predicted ranges but above the point estimates. `superblocks=` equals the required bytes at all three geometries.
- Does not fit on time: both ratios are above 1.10, and both medians are above the predicted ranges (A 480 to 580, C 240 to 300 us).

**Surprises and unfinished**
- Document reads are slower than `sb_containers_packed`: 548.09 against 429.39 us at A (+28 %), 231.89 against 173.52 us at C (+34 %).
  Not profiled; the extra width pass on entering a chunk and the subtraction are candidates, not measured causes.
- The two savings (residuals, and free values for one-document superblocks) were not measured separately. Only 64/1 was timed.
- While writing this report I ran `cargo fmt`, which was not needed. No source file changed (modification times, no rebuild needed).
