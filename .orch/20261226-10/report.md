id: 20261226-10
branch: exp/20261226-10
commit: 1d5605a
format: s16_pfor128_skip

**What it stores.** An ordinary inverted index in blocks of 128 postings. Each block has a 9-byte skip entry (last document, where its bytes start, how its values are packed). Its bytes are the document gaps as Simple16 words (32 bits: 4 choose one of 16 layouts, 28 hold 1 to 28 gaps), then the values bit-packed at the cheapest width, with the few larger ones stored as exceptions. Only the gap coding and the skip entry (1 byte shorter) differ from `pfor128_skip`. The superblock level uses the same encoder.

**Tests.** Gate: PASS (188 library tests, 5 of them this format's, plus the integration tests). The gate filters out the reader tests (55 library tests, all of `tests/access.rs` and `tests/access_timed.rs`). I ran the relevant ones in this report turn: this format's 8 unit tests (3 are reader tests), `access` 8 and `access_timed` 2 all pass.

**Job.** DONE, rc 0, 4 min 0 s (size step 128.9 s, timing step 78 s).

| geometry | total bytes | document level | superblock level | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 3,468,562,793 | 2,555,731,114 | 912,831,679 | 18.4873 | yes (0 failures) |
| 64/1 | 3,186,750,194 | 2,555,731,114 | 631,019,080 | 16.9852 | yes (0 failures) |
| 128/1 | 2,983,139,925 | 2,555,731,114 | 427,408,811 | 15.9000 | yes (0 failures) |

**Replay time at 64/1 (lab replay, kept terms only; 6,980 queries)**

| config | median us | p99 us | ns/decoded number | x dense SIMDBP | within +10 % | maxima median us | superblock reads median us |
|---|---|---|---|---|---|---|---|
| A | 1169.26 | 2229.04 | 0.596 | 2.749 | no | 73.71 | 1095.58 |
| C | 455.57 | 894.88 | 0.373 | 1.750 | no | 72.23 | 383.12 |

**How the readers find their bytes**
- All superblock maxima: read only the superblock level, walking its chunk entries in order; each entry points to that chunk's superblock numbers and maxima.
- One superblock: binary search the chunk entry, test the superblock's bit, search the skip entries from the block that entry names, then decode that whole block (kept for the next reads) and go on only while the superblock may continue.

**Surprises and open points**
- Smaller than predicted: 3.187 GB at 64/1 (range 3.23 to 3.47), and the document level is also below its range. Simple16 gaps beat patched gaps instead of losing to them: the document level is 62,087,369 B below `pfor128_skip`, of which 11,740,764 B is the shorter skip entry and 50,346,605 B the gap codec.
- Slower than `pfor128_skip`: 1.49 x at A (786.97 us) and 1.38 x at C (330.05 us). Both times are inside the predicted ranges.
- No second round by the task's rule: 64/1 is 101,484,279 B above `sb_containers_nibbles_implied` (3,085,265,915 B), which is also faster (397.27 / 210.54 us).
- Superblock reads are about 94 % of the time at A. The likely cause of the slowdown is decoding Simple16 word by word with a branch on the layout; this was not profiled. The gap decoder has no explicit SIMD, and no other version was timed.
- The superblock level has exactly the expected bytes at all three sizes, and the answer hashes for A and C equal those of `pfor128_skip`.
- Limit of the format: a gap minus 1 must be below 2^28, which always holds for these 8.8 million documents.
