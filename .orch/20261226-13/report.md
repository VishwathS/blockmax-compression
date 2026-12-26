id: 20261226-13
branch: exp/20261226-13
commit: e51e617
format: min_nibbles_pfor

**Result: negative by the task's criteria.** Choosing per term saves 0.10 % at 64/1 (2 % was needed). Both replay times are within +10 %.

**What it stores.** Each nonempty term is encoded as `sb_containers_nibbles_implied` (documents in lists or bitmaps per superblock) and as `pfor128_skip` (patched blocks of 128 postings with skip entries). The one with fewer bytes over both levels is kept unchanged, plus one tag byte (0 or 1). A tie goes to the containers; an empty term takes 0 bytes.

**Tests.** Main gate PASS (fmt, clippy, tests). It skips the reader tests, which ran separately and passed: 60 library, 8 `access`, 2 `access_timed`. The format has 5 tests (winner by density, winner by length, tie, empty term, bad tag) and its readers 2 (both sides forced on simple and edge-case lists).

**Job.** DONE, rc 0, 5 min 0 s (12 expected). All 28,638 terms, 1,500,950,638 postings; timing step ok.

| geometry | total bytes | bits/posting | round trip | saved vs `sb_containers_nibbles_implied` |
|---|---|---|---|---|
| 32/1 | 3,341,751,691 | 17.8114 | yes, 0 failures | 2,481,627 B (0.07 %) |
| 64/1 | 3,082,172,561 | 16.4278 | yes, 0 failures | 3,093,354 B (0.10 %) |
| 128/1 | 2,900,434,981 | 15.4592 | yes, 0 failures | 2,923,828 B (0.10 %) |

**Replay at 64/1 (lab replay, kept terms only), 6,980 queries**

| config | median us | p99 us | ns per decoded number | x dense SIMDBP | within +10 % | median of `sb_containers_nibbles_implied` |
|---|---|---|---|---|---|---|
| A | 423.79 | 880.34 | 0.302 | 0.996 | yes | 397.27 (this is 6.7 % slower) |
| C | 216.78 | 451.42 | 0.209 | 0.833 | yes | 210.54 (this is 3.0 % slower) |

**How the readers find their bytes**
- All superblock maxima: read the tag (last byte of `superblocks`), then that side's reader walks the chunk entries, superblock numbers and maxima in `superblocks` only.
- One superblock: read the tag once per term, then containers go through the chunk entry and stored counts to the body in `blocks`; pfor goes through the chunk entry and skip entries to its 128-posting block, decoded whole and kept for later reads.

**Where the winner changes (synthetic random lists, values 1 to 255; not real data)**
- Long lists over 1,048,576 documents, same winner at sb 32, 64 and 128: pfor at one posting per 1, 4, 16 and 64 documents on average; containers at one per 2, 256 and 1,024.
- Short lists at sb 64: the change is at 23 to 25 postings (one per 8 documents) and at 48 postings (one per 64).

**Surprises and open points**
- The saving is far below the predicted 3 %, and all three totals are just above the predicted ranges. They respect the hard bound (smaller candidate plus 28,638 B).
- Not measured: how many terms, postings or query reads go to each side. The bench does not count tags (as the task asked), so the cause of the small saving is not shown directly.
- Deviation: the task said both "tag at the start" and "follow `mix1_t56_sbc`", which has it at the end. It is at the end, so stored offsets and the existing readers work unchanged. The size is the same.
- The baseline sizes and times are the task's figures, not rerun in this job. No existing reader was copied or changed.
