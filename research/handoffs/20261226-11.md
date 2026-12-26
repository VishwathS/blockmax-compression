# HANDOFF

Three sections, written by the orchestrator (orch/run_night.sh) and the planner. `## Queue` holds up to
3 task blocks, each headed `### Task <id>`, written by the planner in one task turn and run in order by the
coder. The coder's reports are copied into `## Reports` (`### Report <id>`) by the orchestrator. In one review turn
the planner writes one `### Decision <id>` block per reviewed task into `## Decisions`. The orchestrator reads the
`key: value` lines exactly as shown, so keep them at the start of a line. Before a new queue is written, the
orchestrator copies this whole file to `handoffs/<id>.md` for every task of the old queue.

## Queue

### Task 20261226-10
id: 20261226-10
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format name to register: `s16_pfor128_skip`. Job: `bs1_bench --format s16_pfor128_skip --sb 32,64,128`, then the replay at 64/1.

1. Question: what do size and replay time become if the document gaps of our inverted index with skip entries are stored in Simple16 instead of
   patched bit-packing?
2. Hypothesis and mechanism: Simple16 packs as many numbers as fit into each 32-bit word (28 data bits, 16 fixed ways to split them). It adapts
   every 1 to 28 gaps, where a patched block has one width for 128 gaps, so it should follow the short dense runs that the document order
   creates. Against that, each word pays 4 bits for its layout and often leaves bits unused. Parker named Simple16; at block size 1 it has no row.
   Only the gaps use it. Its layouts fit our values badly: 7-bit values go 4 to a word (8 bits each) and 8-bit values 3 to a word
   (10.7 bits), so by arithmetic it would mostly lose to plain bytes there. This also makes the gap codec the only change.
3. Prediction (ESTIMATED): 64/1 about 3.33 GB (range 3.23 to 3.47), against 3.249 for `pfor128_skip`. blocks= about 2.70 GB (2.60 to 2.84): gaps
   1.22 GB (1.12 to 1.36; the patched gaps are about 1.13), values about 1.37 GB, skip entries 0.106 GB. superblocks= 0.631 GB.
   32/1 about 3.61 GB, 128/1 about 3.13 GB.
   Replay: A median about 1,050 us = 2.47 x dense SIMDBP (range 850 to 1,400), C about 460 us = 1.77 x (380 to 580). Expected to miss: a read
   still decodes a whole block, and Simple16 decodes word by word with a branch or a table lookup each. It is run for breadth.
4. What changes, against `pfor128_skip`: only the gap part of each payload, and the skip entry loses the byte that held the gap width.
   Superblock level: byte for byte that of `pfor128_skip` (use `encode_superblocks` of `bp128_skip.rs`).
   Document level (`blocks`), per term, empty term = 0 bytes:
   - u32 number of postings, then one 9-byte skip entry per block of 128: u32 last document, u32 offset of the block's payload, u8 for the values
     (width and exception bit, as in `pfor128_skip`);
   - one payload per block: the gaps minus 1 (counted as in `pfor128_skip`) with `s16_encode` of `src/lab/simple.rs`, each block its own stream, then
     the value part exactly as `push_part` of `pfor128_skip.rs` writes it. The value part starts where the gap words end.
   Raising the visibility of helpers in `pfor128_skip.rs`, `bp128_skip.rs` and their readers is fine; do not change what they do.
   The two reads:
   - All superblock maxima: the superblock level only, as the `pfor128_skip` readers do it (`Timed::maxima` of `readers/sb_containers_simd.rs`;
     `sb_containers::Reader.read_maxima` for the counting reader).
   - One superblock: as in the `pfor128_skip` readers. Binary search for the chunk entry, test the superblock's bit, search the skip entries from
     the entry's posting block, decode that block (Simple16 gaps, running sum, patched values), keep it in the State, and go on to the next block
     only while the superblock may continue.
   In the timed reader do not use the plain `s16_decode` loop. Suggested: one `match` on the 4-bit layout with fixed shifts and masks per arm,
   always writing all slots of the word into a buffer with 28 spare places. Test it against `s16_decode`.
   Unit tests: the edge lists of `pfor128_skip`; words of every one of the 16 layouts; a last word that is only partly used; a
   superblock spread over two blocks; hand-written bytes for one short list; superblocks= equal to `pfor128_skip`; timed against counting reader.
5. Measurement: total, blocks= and superblocks= bytes and round trip at 32/1, 64/1, 128/1; replay medians and p99 at A and C, with maxima and
   superblock medians apart. Baselines: dense SIMDBP first (37.488 GB, 425.30 / 260.30 us), `pfor128_skip` (3,530,650,162 / 3,248,837,563 /
   3,045,227,294 B; blocks= 2,617,818,483; 786.97 / 330.05 us), and the best that fits, `sb_containers_nibbles_implied` (3,085,265,915 B at 64/1,
   397.27 / 210.54 us). The blocks= difference to `pfor128_skip`, plus 1 byte per block (11,740,764 blocks), is the exact price of the gap codec.
6. Success: round trip on all terms, both readers pass the frozen checks, superblocks= equals 912,831,679 / 631,019,080 / 427,408,811 B, blocks= the
   same at every S. The row is useful whether it fits or not. A second round (faster reader) is earned only if 64/1 is below 3,085,265,915 B, which
   needs blocks= below 2,454,246,835 B. Stop if a round trip fails or superblocks= differs (a bug).
7. Run time: `pfor128_skip` ran with the same frame inside its 10-minute plan. Plan 10, hard limit 30.

### Task 20261226-11
id: 20261226-11
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format name to register: `qmx_pfor128_skip`. Job: `bs1_bench --format qmx_pfor128_skip --sb 32,64,128`, then the replay at 64/1.

1. Question: what do size and replay time become if the document gaps of our inverted index with skip entries are stored in a QMX-style code?
2. Hypothesis and mechanism: QMX (Trotman 2014) packs as many numbers as fit into each 128-bit or 256-bit word, all at one width, and keeps the
   widths in separate selector bytes with a repeat count. The width adapts every 4 to 128 gaps, and a word is unpacked with a few vector
   instructions. It should decode faster than Simple16, but one large gap widens a whole word and there are no exceptions, so it should be larger.
   Parker named it by email and again in the meeting of 2026-11-12; it has no row at any geometry.
   Only the gaps use it, so the gap codec is the only thing compared; the values keep the patched packing.
3. Prediction (ESTIMATED): 64/1 about 3.53 GB (range 3.36 to 3.71), against 3.249 for `pfor128_skip`. blocks= about 2.90 GB (2.73 to 3.08): gaps
   with selectors 1.42 GB (1.25 to 1.60; the patched gaps are about 1.13), values about 1.37 GB, skip entries 0.106 GB. superblocks= 0.631 GB.
   32/1 about 3.81 GB, 128/1 about 3.33 GB.
   Replay: A median about 800 us = 1.88 x dense SIMDBP (range 680 to 1,000), C about 335 us = 1.29 x (280 to 420). Expected to miss, because a
   read still decodes a whole block of 128 for a few postings.
4. What changes, against `pfor128_skip`: only the gap part of each payload, its place (after the values), and the skip entry loses the byte that
   held the gap width. This task does not depend on 20261226-10, whose code is not on this branch.
   Superblock level: byte for byte that of `pfor128_skip` (use `encode_superblocks` of `bp128_skip.rs`).
   Document level (`blocks`), per term, empty term = 0 bytes:
   - u32 number of postings, then one 9-byte skip entry per block of 128: u32 last document, u32 offset of the block's payload, u8 for the values
     (width and exception bit, as in `pfor128_skip`);
   - one payload per block: the value part exactly as `push_part` of `pfor128_skip.rs` writes it, then the selector bytes, then the words. The items
     are the gaps minus 1, counted as in `pfor128_skip`.
   Words, as width x items. 16 bytes: 1x128, 2x64, 3x40, 4x32, 5x24, 6x20, 8x16, 10x12, 16x8, 32x4; item i sits in 32-bit lane i mod 4 at bit
   (i div 4) x width. 32 bytes: 7x36, 9x28, 12x20, 21x12; item i sits in 64-bit lane i mod 4 at bit (i div 4) x width. Width 0 has no word
   and means that all remaining items of the block are 0. These are 15 cases, so the case fits in 4 bits.
   A selector byte is the case in the high 4 bits and (number of consecutive words of that case - 1) in the low 4 bits.
   Encoder, greedy: at each position take the smallest width at which the next items all fit, as many as the word holds or as many as are left in
   the block. Missing items of the last word are 0, and the trailing zero bytes of a block's last word are not stored.
   Decoder: walk the selectors, adding up items, until the block's length is reached; that gives the number of selector bytes and so where the
   words start. The last word ends where the payload ends (the next entry's offset, or the end of the level). Copy it into a zeroed 32-byte
   buffer first, because the bytes after it belong to something else.
   The two reads:
   - All superblock maxima: the superblock level only, as the `pfor128_skip` readers do it (`Timed::maxima` of `readers/sb_containers_simd.rs`;
     `sb_containers::Reader.read_maxima` for the counting reader).
   - One superblock: as in the `pfor128_skip` readers. Binary search for the chunk entry, test the superblock's bit, search the skip entries from
     the entry's posting block, decode that block (patched values, QMX-style gaps, then the running sum), keep it in the State, and go on to the
     next block only while the superblock may continue.
   Timed reader: per word, shift and mask the whole vector once per row of 4 items (SSE2 for 16-byte words, AVX2 for 32-byte ones, checked at run
   time) into a buffer with at least 128 spare places. Keep a scalar decoder as the reference and as the fallback.
   Say in the module comment that this is QMX-style, written from its published idea in blocks of 128, and not checked against the author's code.
   Unit tests: the edge lists of `pfor128_skip`; every one of the 15 cases, full and as a partly used last word; the repeat
   limit of 16 words, with 128 items of 32 bits (32 words, 2 selectors, tested on the gap part alone); 128 zeros (one selector, no word); trailing zero bytes dropped; vector against scalar decoder; superblocks= equal to `pfor128_skip`; timed against
   counting reader.
5. Measurement: total, blocks= and superblocks= bytes and round trip at 32/1, 64/1, 128/1; replay medians and p99 at A and C, with maxima and
   superblock medians apart. Baselines: dense SIMDBP first (37.488 GB, 425.30 / 260.30 us), `pfor128_skip` (3,530,650,162 / 3,248,837,563 /
   3,045,227,294 B; blocks= 2,617,818,483; 786.97 / 330.05 us), and the best that fits, `sb_containers_nibbles_implied` (3,085,265,915 B at 64/1,
   397.27 / 210.54 us). The blocks= difference to `pfor128_skip`, plus 1 byte per block (11,740,764 blocks), is the exact price of the gap codec.
6. Success: round trip on all terms, both readers pass the frozen checks, superblocks= equals 912,831,679 / 631,019,080 / 427,408,811 B, blocks= the
   same at every S. The row is useful whether it fits or not. A second round is earned only if 64/1 is below 3,085,265,915 B, which needs
   blocks= below 2,454,246,835 B. Stop if a round trip fails or superblocks= differs (a bug).
7. Run time: `pfor128_skip` ran with the same frame inside its 10-minute plan. Plan 10, hard limit 30.

## Reports

### Report 20261226-10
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

### Report 20261226-11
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

## Decisions

### Decision 20261226-10
id: 20261226-10
decision: KEEP
reason: gate PASS, all terms round-trip, timing ok; 3.187 GB at 64/1 (0.0850 x dense SIMDBP), A 1169.26 us (2.749 x) and C 455.57 us (1.750 x) in lab replay, kept terms only: misses the time target, kept as the measured row for Simple16 gaps
claim: provisional

### Decision 20261226-11
id: 20261226-11
decision: KEEP
reason: gate PASS, all terms round-trip, timing ok; 3.443 GB at 64/1 (0.0918 x dense SIMDBP), A 876.32 us (2.060 x) and C 359.60 us (1.381 x) in lab replay, kept terms only: misses the time target, kept as an upper bound for QMX-style gaps
claim: provisional
