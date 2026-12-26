id: 20261225-11
branch: exp/20261225-11
commit: a54e3b6
format: t56_bitmap

### What it stores
Slots are cut into groups of 256, at both the document and the superblock level. A bitmap marks the non-empty groups, and only those have a directory entry (u16 offset, kind byte; one u32 base per 32 entries). One u32 rank per 8 bitmap words speeds up counting bits. A group is up to 56 (position, value) byte pairs if that is smaller, otherwise 256 SIMDBP-packed values. The format already existed; this task adds only its readers, and the size is unchanged.

### Tests
- Orchestrator gate: PASS. By design it skips the reader tests (`--skip reader_check --skip access::readers::`).
- Full unfiltered `cargo test --release --offline`, run for this report: 315 passed, 0 failed, 1 ignored (opt-in stress test). This includes the 5 new reader tests and the shared checks in `tests/access.rs` and `tests/access_timed.rs`.

### Job
DONE, rc 0, 2 min 0 s (size step 41.9 s, timing step 38 s). Timing step: ok.

| geometry | total bytes | document level | superblock level | bits/posting | round trip |
|---|---|---|---|---|---|
| 64/1 | 4,528,985,455 | 3,775,299,860 | 753,685,595 | 24.1393 | yes (0 failures) |

Lab replay, kept terms only (6,980 queries, 64/1):

| config | median us | p99 us | ns/number | x dense SIMDBP | within +10 % |
|---|---|---|---|---|---|
| A | 357.40 | 737.10 | 0.289 | 0.840 | yes |
| C | 194.89 | 399.12 | 0.225 | 0.749 | yes |

### How the readers find their bytes
- All maxima: walk the superblock bitmap; set bits come in rank order, so a counter gives each entry, then base + offset gives the group's bytes.
- One superblock j: test the bit of document group j x 64 / 256; if set, rank = stored rank + bits before it in its 8-word span, then base + offset; the last decoded group is reused.

### Against the task
- Both medians are inside the predicted ranges (A 300 to 390, C 170 to 225 us) but above the point predictions (330 and 190 us).
- Against `t56_fdir` (6.939 GB; 307 / 175 us as quoted in the task): 34.7 % smaller, about 16 % slower at A and 11 % slower at C. Nearly all of the saving is at the document level.
- The task expected this to be the smallest timed layout inside the target. It is not: `t56sb_containers` (20261225-10, earlier tonight) is smaller, 3.652 GB, and also inside, at 1.094 x (A) and 0.943 x (C). `t56_bitmap` is faster than it at both.

### Notes
- The payload can start at an odd byte, so packed groups are first copied to an aligned array. The times include that copy; its cost was not measured separately.
- Only 64/1 was timed. Nothing is unfinished.
