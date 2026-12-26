# HANDOFF

Three sections, written by the orchestrator (orch/run_night.sh) and the planner. `## Queue` holds up to
3 task blocks, each headed `### Task <id>`, written by the planner in one task turn and run in order by the
coder. The coder's reports are copied into `## Reports` (`### Report <id>`) by the orchestrator. In one review turn
the planner writes one `### Decision <id>` block per reviewed task into `## Decisions`. The orchestrator reads the
`key: value` lines exactly as shown, so keep them at the start of a line. Before a new queue is written, the
orchestrator copies this whole file to `handoffs/<id>.md` for every task of the old queue.

## Queue

All times below are lab replay, kept terms only, 64/1; A and C are the two search configs. "SIMDBP" is the dense
baseline: 37.488 GB, 425.3 us at A, 260.3 us at C (stored numbers). About 6 % between builds counts as noise, so a ratio
from 1.04 to 1.16 is "borderline". The three tasks are independent: none may use another one's code.

### Task 20261225-12
id: 20261225-12
expected_minutes: 6
hard_limit_minutes: 18
geometry: 64/1
Format name to register: `sb_containers_simd` (job: `bs1_bench --format sb_containers_simd --sb 64`).

1. Question: does `sb_containers` (3.456 GB, 695 / 468 us) miss the time target because of its layout, or only because its
   reader is plain scalar code?
2. Hypothesis and mechanism: the reader. Reading all superblock maxima takes 323 us, against about 94 us for T56 maxima,
   because the scalar loop finds one set bit at a time and adds one maximum at a time. In chunks with 32 or more occupied
   superblocks the numbers are a 256-bit bitmap and the maxima are plain bytes in order, so 8 slots can be done at once.
   Document bitmaps can be expanded in the same way.
3. Prediction: size exactly 3,455,593,380 B at 64/1, the same as `sb_containers`. Time: maxima 130 us (110 to 170), one-superblock
   reads at A 330 us (300 to 372). Total A about 460 us = 1.08 x SIMDBP (410 to 530), C about 260 us = 1.00 x (230 to 300).
4. What changes: only the reader. `src/bs1/formats/sb_containers_simd.rs` delegates encode and both decodes to
   `SbContainers`, so the bytes are identical ON PURPOSE. This is Vishwath's queue item 4 and not a redundant format. Do not
   edit `sb_containers.rs` or its frozen reader; copy what you need into `src/access/readers/sb_containers_simd.rs`. The
   counting reader (`Layout`) can delegate to the existing one, with `format()` returning the new format.
   How the reads find their bytes (as in `sb_containers`):
   - All maxima: walk the 11-byte chunk entries, then each chunk's numbers and maxima. For a bitmap chunk, take each nonzero
     bitmap byte: load the next 8 maxima, shuffle them into their slots with a 256-entry table (`pshufb`), widen to u16,
     multiply by w, saturating add into 8 slots of `ub`, and advance by the popcount. Chunks with fewer than 32 numbers stay scalar.
   - One superblock: find the chunk entry, load the chunk once (occupied bits, place of each container), then one container
     and its values. Use the same 8-slot step for document bitmaps; position lists stay scalar. The loop that turns 256 counts
     into offsets may be vectorised too, if it stays simple. In the report, say which parts were changed.
   Details to respect: arithmetic must equal `bump` (wrapping multiply, saturating add); the last chunk may have fewer than 256
   superblocks, so never write 8 slots past the end of `ub`; `Stored` has only 16 bytes of padding. The shuffle needs SSSE3 or
   AVX2: detect it at run time, keep a scalar fallback, and put the feature boundary around a whole pass or chunk, not
   around each 8-slot step, or the call cost eats the gain.
   Unit tests: shuffle path equals scalar path for all 256 byte patterns, saturation, chunks of 31, 32 and 256 superblocks, a short last
   chunk, and sb 32, 64 and 128.
5. Measurement: total bytes and round trip from the bench; replay medians and p99 at A and C, with maxima_median_us and
   superblock_median_us apart. Compare with SIMDBP first, then `sb_containers` (323 maxima + 372 documents at A), then
   `t56sb_containers` (3.652 GB, 465 / 245 us, timed tonight).
6. Success: at most 1.10 x at A and C; that makes it the smallest layout that fits, 196.9 MB under `t56sb_containers`.
   Failure: above 1.16 x at A, which says that the layout, or the document reads, is the limit. In between: borderline. Stop: if the
   size differs by one byte from `sb_containers`, or the replay's hash of bounds and scores differs from the other layouts, it is a bug.
7. Run time: about 1 minute for the bench at one geometry plus 1 to 3 minutes of replay; plan 6, hard limit 18.

### Task 20261225-13
id: 20261225-13
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1
Format name to register: `sb_containers_packed` (job: `bs1_bench --format sb_containers_packed --sb 32,64,128`).

1. Question: how many bytes does packing the values inside `sb_containers` save, and how much slower does a one-superblock read get?
2. Hypothesis and mechanism: values are 1,501 MB of the 3,456 MB at 64/1, one plain byte each. A superblock's maximum is already
   stored, and no value in that superblock is larger, so bits(maximum) is a valid width for all its values and needs no width
   field. One large value then widens only its own superblock, not a run of 32 postings.
3. Prediction (the average width is an ESTIMATE from the value histogram and the 7.36 bits of 32-value chunks): about 6.9 bits
   per value (6.6 to 7.2), so -206 MB at 64/1 (-150 to -263). Totals about 3,249 MB at 64/1 (3,193 to 3,306), 3,570 MB at 32/1
   (3,510 to 3,630) and 3,020 MB at 128/1 (2,960 to 3,075). Time: maxima unchanged at 323 us; one-superblock reads at A from about
   372 to 430 us (390 to 480). Total A about 755 us = 1.77 x SIMDBP, C about 495 us = 1.90 x. A miss in total is expected, because the
   slow maxima pass is kept on purpose; the document part is what this task measures.
4. What changes: only the values part of each chunk body in `blocks`. It becomes one bit stream per chunk: for each occupied superblock in
   order, its k values at width 8 - leading_zeros(maximum as u8), least significant bit first, with no padding between superblocks,
   rounded up to a whole byte at the end of the chunk. Fixed: containers, counts, numbers, maxima, the 11-byte entries,
   and the maxima reader (reuse or copy the scalar one, do not tune it).
   How the reads find their bytes:
   - All maxima: exactly as in `sb_containers`, from the superblock level alone.
   - One superblock: find the chunk entry and load the chunk once. Counts give each container's place, and counts times widths
     (from the chunk's maxima) summed over earlier superblocks give each value run's start bit. Then read one container and k values
     at that width. `timed::load` at the start byte plus a shift gives at least 57 usable bits, so 7 values fit in one load
     (8 when the width is at most 7). `pdep` is optional, with run-time detection and a fallback.
   In the counting reader, the chunk's maxima are now also read when a chunk is loaded: count those bytes and items, and keep the
   counting and timed tallies equal. Unit tests: maxima 1, 127, 128 and 255; superblocks with 1 posting and with all S postings; runs that
   straddle bytes; the last run at the very end of the level; chunks of 31, 32 and 256 superblocks.
5. Measurement: bytes per level at all three geometries and the round trip; replay at 64/1, A and C, with maxima_median_us and
   superblock_median_us apart. Compare with SIMDBP, with `sb_containers` (3,801,040,943 / 3,455,593,380 / 3,199,697,065 B), and with
   pef (3.152 GB, 915 / 559 us) as the next smaller timed layout. superblocks= must equal the `sb_containers` row to the byte.
   In the report, derive bits per value from the drop in blocks= (exact up to the per-chunk rounding).
6. Success: at least 100 MB saved at 64/1 with superblock_median_us at A at most 410 us (about +10 %). Then packed values are worth
   joining with a fast maxima pass in a later task. Failure: under 69 MB saved (2 %), or more than 25 % slower document reads. In between: record
   the price in us per 100 MB. Stop: if superblocks= differs from `sb_containers`, it is a bug.
7. Run time: `mix1_t56_sbc` and `t56sb_containers` took 137 and 154 s for three geometries, plus 1 to 3 minutes of replay; plan 10, hard limit 30.

### Task 20261225-14
id: 20261225-14
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1
Format name to register: `mix5_t56_sbc` (job: `bs1_bench --format mix5_t56_sbc --sb 32,64,128`).

1. Question: if the busiest 5 % of terms (1,432) use the fast layout `t56_fdir` instead of the busiest 1 % (287), does the mix fit the
   time target, and at what size?
2. Hypothesis and mechanism: queries reuse a few terms. The busiest 1 % cover 34.0 / 29.5 % of term occurrences (held-in / held-out
   queries) and the busiest 5 % cover 69.7 / 65.1 % (checkpoints/L2.md). The 1 % mix closed about 37 % (A) and 41 % (C) of the time gap between
   its parents, close to its share of occurrences, so the 5 % mix should close roughly 70 to 75 %. Each term moved to `t56_fdir` pays about
   110 KB of fixed directory at 64/1, however short it is.
3. Prediction: 64/1 about 3.86 GB (3.75 to 3.97): 3.456 GB + 157 MB of directory (arithmetic, 1,432 terms) + about 250 MB of costlier groups
   (a guess; the 1 % mix had about 75 MB). Time: A about 416 us = 0.98 x SIMDBP (380 to 470), C about 245 us = 0.94 x (225 to 285).
4. What changes against `mix1_t56_sbc`: only the cut-off, `TOP_5` instead of `TOP_1`. Fixed: both layouts, the tag byte at the end of
   `superblocks`, and the held-in query ranking (`lab::query_traffic::rank`, called by the encoder only). Reuse the public `Side` and
   `encode_as` from `mix1_t56_sbc.rs`. The new reader file may delegate to that mix's readers, since they follow only the stored tag;
   do not change the behaviour of `mix1_t56_sbc`.
   How the reads find their bytes: the last byte of `superblocks` names the side, then both reads run as in that parent. In `t56_fdir`: a fixed
   100-byte record, then one group. In `sb_containers`: a chunk entry, the counts, then one container.
   Unit tests: synthetic lists are never busy terms, so test the `t56_fdir` side by calling `encode_as` directly, and test both readers on
   both sides under the new name.
5. Measurement: bytes per level at all three geometries and the round trip; replay medians and p99 at 64/1, A and C, both parts. Compare
   with SIMDBP, then `t56sb_containers` (3.652 GB, 465 / 245 us), `mix1_t56_sbc` (3.562 GB, 549 / 349 us) and `t56_bitmap` (4.529 GB, 357 / 195 us).
   The replay uses all dev queries, held-in ones included, so the time is slightly favourable: say so in the report.
6. Success: below 1.04 x at A and C with a total under 4.0 GB, which makes it the smallest layout that fits clearly (today `t56_bitmap`,
   4.529 GB). Failure: above 1.16 x at A, or larger than `t56sb_containers` without being faster at A by more than 6 %. Either way it gives the
   second point on the size and time curve. Stop: a total at 64/1 below 3,561,756,052 B (the 1 % mix) would be unexpected; check the tag choice first.
7. Run time: the 1 % mix took 137 s for three geometries, plus 1 to 3 minutes of replay; plan 10, hard limit 30.

## Reports

### Report 20261225-12
id: 20261225-12
branch: exp/20261225-12
commit: 356d597
format: sb_containers_simd

##### What it stores
Exactly the bytes of `sb_containers`, on purpose. Superblocks are grouped in chunks of 256. A chunk lists its occupied
superblocks (a position list below 32, else a 256-bit bitmap), their maxima and their document counts. Each superblock
has a document position list or a bitmap; all values are raw single bytes. Only the reader is new.

##### Tests
- Gate PASS: 310 passed, 0 failed, 1 ignored. Reader tests, run separately: 24 passed, 0 failed (`20261225-12.readers.log`).
- Five are new: same bytes as `sb_containers`; shuffle = scalar for all 256 byte patterns; chunks of 31/32/256 and short
  last chunks; full and empty terms; saturation. sb 32, 64 and 128 are covered.

##### Job: DONE, rc 0, 2 min 0 s
| geometry | total bytes | block bytes | superblock bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 64/1 | 3455593380 | 2476702298 | 978891082 | 18.4182 | yes (0 failures) |

Replay time (lab replay, kept terms only), per query:
| config | median us | p99 us | ns/decoded number | x dense SIMDBP | within +10 % | maxima us | superblocks us |
|---|---|---|---|---|---|---|---|
| A | 325.52 | 664.73 | 0.266 | 0.765 | yes | 87.25 | 237.65 |
| C | 180.51 | 374.30 | 0.189 | 0.693 | yes | 86.47 | 92.84 |

##### How the readers find their bytes
- All maxima: walk the 11-byte chunk entries in order; each gives the offset of its chunk's numbers, then maxima.
- One superblock: binary search for the chunk entry, sum the chunk's counts into offsets once, then rank gives container and values.
- Vectorised (AVX2): maxima of bitmap chunks, values of bitmap superblocks, count sums. Scalar: position lists, entry search.

##### Surprises and limits
- Much faster than predicted (A 460, C 260 us). The task quotes 695 / 468 us for the scalar reader: 2.1x and 2.6x faster.
  So the scalar reader, not the layout, missed the target. The gain was not split between the three vectorised loops.
- Stop checks pass: same size as `sb_containers` to the byte; the A and C replay hashes equal those of tasks 09, 10 and 11.
- 196,878,074 B smaller than `t56sb_containers` (465.31 / 245.47 us), and faster. That format's superblock reads (370 us at A)
  are close to our old scalar ones (372 us), so a SIMD reader might speed it up too; not tested.
- Load was 2.5 to 3.1 during the replay (1.7 to 1.9 noted for tasks 09 to 11); the repeats still agree within 0.6 %.
- Report turn: I ran `cargo fmt` by mistake (this turn may only write this file). It changed no source file.
- Unfinished: nothing in the task. Only 64/1 was measured.

### Report 20261225-13
id: 20261225-13
branch: exp/20261225-13
commit: 9d1379a
format: sb_containers_packed

##### What it stores
Same as `sb_containers`: chunks of 256 superblocks; per non-empty superblock its number, maximum and posting count, and a container (position array or bitmap). Only the values change: each superblock's values are packed at the bit width of its stored maximum, in one bit stream per chunk. No width is stored.

##### Tests
- Orchestrator gate: PASS. It filters out the reader tests.
- Full unfiltered `cargo test --release --offline`, run for this report: 335 passed, 0 failed, 1 ignored (opt-in stress test). Includes this format's 4 format tests and 2 reader tests, and the shared checks in `tests/access.rs` and `tests/access_timed.rs`.

##### Job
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

##### How the readers find their bytes
- All maxima: walk the chunk entries in the superblock level; each gives its chunk's numbers and maxima (the scalar `sb_containers` reader, reused).
- One superblock: binary search the chunk entry, turn counts and maxima into container offsets and value start bits once per chunk, then read one container and its k values.

##### Against the task, and notes
- Superblock level equals `sb_containers` to the byte at all three geometries, so the stop condition is not hit.
- Size: slightly better than the predicted range at 32/1 and 64/1 (3,510 and 3,193 MB were the low ends), inside it at 128/1. Time: close to the predictions (A 755, C 495, superblock reads at A 430 us).
- Verdict: in between. The saving passes (at least 100 MB), but superblock reads at A take 429 us, over the 410 us limit. Against the 372 us the task quotes for `sb_containers` (an earlier build) that is +15 %, or about 22 us per 100 MB saved.
- Against `pef` (3.152 GB, 915 / 559 us, quoted in the task): about 1.2 % larger, 18 % faster at A, 12 % faster at C.
- The total misses the target as expected: the slow maxima pass was kept on purpose. `sb_containers_simd` (20261225-12) does maxima in 87 us and superblock reads at A in 238 us on plain bytes. This format with a tuned reader is untested.
- Values are unpacked one at a time, 7 per 8-byte load; the optional `pdep` was not used. Only 64/1 was timed. Nothing the task required is unfinished.

### Report 20261225-14
id: 20261225-14
branch: exp/20261225-14
commit: 8fde934
format: mix5_t56_sbc

**Stores:** each term in one of two existing layouts. The 1,432 terms (5 %) that held-in queries use most are stored as `t56_fdir` (fast, large);
all others as `sb_containers` (small). One tag byte at the end of `superblocks` names the layout; an empty term has no bytes and no tag. Only the
cut-off differs from `mix1_t56_sbc` (287 terms).

**Tests:** main gate PASS (312 passed, 0 failed, 1 stress test ignored). It skips the reader tests, which ran separately: 21 passed, 0 failed.
New tests: the cut-off at rank 1431/1432, the round trip on both sides, and both readers on both sides (sb 32, 64, 128).

**Job:** DONE, rc 0, 3 min 0 s (planned 10); size step 127.6 s, timing step 44 s.

| geometry | total bytes | blocks | superblocks | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 4,169,306,878 | 2,858,190,497 | 1,311,116,381 | 22.2222 | yes, 0 failures |
| 64/1 | 3,825,660,654 | 2,892,953,883 | 932,706,771 | 20.3906 | yes, 0 failures |
| 128/1 | 3,569,424,585 | 2,920,436,315 | 648,988,270 | 19.0249 | yes, 0 failures |

**Replay at 64/1 (lab replay, kept terms only).** "Maxima" and "documents" are the medians of the two parts.

| config | median us | p99 us | ns/number | x dense SIMDBP | within +10 % | maxima us | documents us |
|---|---|---|---|---|---|---|---|
| A | 432.93 | 866.60 | 0.354 | 1.018 | yes | 137.35 | 290.26 |
| C | 253.23 | 541.62 | 0.297 | 0.973 | yes | 136.50 | 113.10 |

**How the readers find their bytes** (both read the tag first, then run that layout's own reader):
- Every superblock maximum: `t56_fdir` walks its 100-byte records and their groups; `sb_containers` walks its chunk entries and the maxima in each chunk body.
- Documents of one superblock: `t56_fdir` goes to one fixed-position record, then one group; `sb_containers` to a chunk entry, the counts, then one container.

**Against earlier rows (64/1; A / C medians)**
- `t56sb_containers` (3.652 GB, 465 / 245 us): this mix is 4.7 % larger, 7.0 % faster at A, 3.2 % slower at C.
- `mix1_t56_sbc` (3.562 GB, 549 / 349 us): 7.4 % larger, 21 % faster at A, 27 % faster at C.
- `t56_bitmap` (4.529 GB, 357 / 195 us): 15.5 % smaller, but 21 % slower at A and 30 % slower at C.

**Result:** the task's success criteria are met (below 1.04 x at A and C, under 4.0 GB). Size and both times fall inside the predicted ranges; both
times are slightly above the point guesses (416 / 245 us). `t56sb_containers` is smaller and also within +10 %, but at A only just (1.094 x).

**Caveats:** the replay uses all dev queries, including the held-in ones that chose the busy terms, so its times are slightly favourable; no
held-out-only time was measured. Timing exists only at 64/1. Nothing else surprising or unfinished.

## Decisions

### Decision 20261225-12
id: 20261225-12
decision: KEEP
reason: gate, round trip and timing ok; same 3.456 GB as sb_containers on purpose, tuned reader at A 325.52 us (0.765 x dense SIMDBP) and C 180.51 us (0.693 x), lab replay, kept terms only: smallest timed layout that fits the target
claim: provisional

### Decision 20261225-13
id: 20261225-13
decision: KEEP
reason: gate, round trip and timing ok; 3.191 GB at 64/1 (-264.5 MB vs sb_containers), but A 748.44 us (1.760 x dense SIMDBP) and C 490.60 us (1.885 x), lab replay, kept terms only: misses the target with an untuned reader
claim: provisional

### Decision 20261225-14
id: 20261225-14
decision: KEEP
reason: gate, round trip and timing ok; 3.826 GB at 64/1, A 432.93 us (1.018 x dense SIMDBP) and C 253.23 us (0.973 x), lab replay, kept terms only: fits, but sb_containers_simd is both smaller and faster
claim: provisional
