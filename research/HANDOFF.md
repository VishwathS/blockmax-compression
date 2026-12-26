# HANDOFF

Three sections, written by the orchestrator (orch/run_night.sh) and the planner. `## Queue` holds up to
3 task blocks, each headed `### Task <id>`, written by the planner in one task turn and run in order by the
coder. The coder's reports are copied into `## Reports` (`### Report <id>`) by the orchestrator. In one review turn
the planner writes one `### Decision <id>` block per reviewed task into `## Decisions`. The orchestrator reads the
`key: value` lines exactly as shown, so keep them at the start of a line. Before a new queue is written, the
orchestrator copies this whole file to `handoffs/<id>.md` for every task of the old queue.

## Queue

All times below are lab replay, kept terms only, 64/1; A and C are the two search configs. "Dense SIMDBP" is the baseline: 37.488 GB,
425.3 us at A, 260.3 us at C (stored numbers). About 6 % between builds counts as noise, so a ratio from 1.04 to 1.16 is "borderline".
The three tasks are independent: none may use another one's code. Existing format and reader files stay unedited; private helpers are
copied into the new file, and the report says which.

### Task 20261226-04
id: 20261226-04
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format name to register: `sb_containers_nibbles_implied`. Job: `bs1_bench --format sb_containers_nibbles_implied --sb 32,64,128`, then the
replay at 64/1.

1. Question: how much smaller does the smallest layout that fits the time target (`sb_containers_nibbles`) get if a superblock with one
   document stores no value, and does it still fit?
2. Hypothesis and mechanism: the value of a lone document IS the superblock maximum, which the superblock level already stores, so its 4 to
   8 value bits are redundant. The document count already says which superblocks these are, so no new metadata is needed. This serves the
   main open question: how far below 3.2 GB a layout can go and still fit.
3. Prediction (ESTIMATED; the number of one-document superblocks was never counted, "about half" is a guess): 64/1 about 3.07 GB (range 3.03
   to 3.11). Arithmetic: 347.9 M occupied superblocks x 40 to 50 % x about 6 to 7 bits = 104 to 152 MB. 32/1 about 3.32 GB (3.25 to 3.40),
   128/1 about 2.90 GB (2.86 to 2.94).
   Replay: A median about 395 us = 0.93 x dense SIMDBP (range 360 to 440), C about 210 us = 0.81 x (190 to 235). One more condition in the
   per-chunk sums costs a little; lone documents skip the unpacking.
4. What changes: only this, against `sb_containers_nibbles`. The superblock level is the same byte for byte apart from the offsets into the
   document level. Document level, one body per chunk of 256 superblocks:
   - the containers, unchanged, those of one-document superblocks included (they say which document it is);
   - the low halves (value & 15) of all postings that sit in superblocks with 2 or more documents, in document order, two per byte, low
     half of the byte first, filled up to a whole byte;
   - one bit stream, least significant bit first, with (value >> 4) of the same postings at width(maximum of their superblock >> 4), 0 to 4
     bits each, filled up to a whole byte.
   The two reads:
   - All superblock maxima: the superblock level only, through the public `Timed::maxima` of `readers/sb_containers_simd.rs` (keep its State
     inside yours); the counting reader calls `sb_containers::Reader.read_maxima`.
   - One superblock: binary search for the chunk entry; on entering a chunk read its numbers, maxima and counts once and build per rank the
     container offset (over ALL superblocks), the number of STORED values before it and the first high bit (both over superblocks with 2 or
     more documents only). Then read one container. With one document, its value is the maximum at that rank: add weight x maximum and stop.
     Otherwise join k low and k high halves as in `sb_containers_nibbles`.
   Start from copies of its AVX2/BMI2 and scalar paths. In the vectorised sums, a count byte of 0 (one document) must give 0 stored values
   and 0 high bits while still adding its container bytes; masking with a compare against zero does it. The number of documents of a
   superblock can no longer be read from the difference of two stored-value sums. Loads must stay inside the level plus its padding.
   Unit tests: a chunk with only one-document superblocks (no value bytes at all); one-document superblocks before, between and after larger
   ones; an odd number of stored values before a superblock; maxima 1, 15, 16, 255; a superblock of all S documents; chunks of 31, 32 and 256
   occupied superblocks; fast path against scalar path; a hand-written byte example; `blocks` length recomputed from the postings alone.
5. Measurement: total, blocks= and superblocks= bytes and round trip at 32/1, 64/1, 128/1; replay medians and p99 at A and C, with maxima and
   superblock medians apart. Baselines: dense SIMDBP first, then `sb_containers_nibbles` (3,513,942,563 / 3,200,525,081 / 2,978,921,836 B;
   396.19 / 209.66 us, document reads 306.69 / 121.59 us). Also give the difference to `sb_containers_res` (3,385,257,762 / 3,122,937,041 /
   2,936,129,510 B): both drop the same values, so it shows whether residuals themselves save anything in containers. That comparison still
   mixes in the 4-bit split, which cost packed values 14.8 / 9.4 / 5.8 MB when every value was stored.
6. Success: round trip on all terms, both readers pass the frozen checks, superblocks= equals 1,375,155,755 / 978,891,082 / 682,031,468 B, both
   ratios at most 1.10, and at least 2 % (64 MB) saved at 64/1. Failure: less than 2 % saved, or A above 1.16 x. Stop if a round trip fails
   or if any geometry comes out larger than `sb_containers_nibbles` (that is impossible by design, so it is a bug).
7. Run time: the parent took 4 min; plan 10, hard limit 30.

### Task 20261226-05
id: 20261226-05
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format name to register: `pfor128_skip`. Job: `bs1_bench --format pfor128_skip --sb 32,64,128`, then the replay at 64/1.

1. Question: what do size and replay time look like for a compressed inverted index with PATCHED blocks of 128 postings and one skip entry per
   block, a fairer inverted-index reference than the unpatched `bp128_skip`?
2. Hypothesis and mechanism: at block size 1 the block maxima are the postings, so this is the ordinary layout the others should be judged
   against (open questions 10b and 40d). In `bp128_skip` one large gap or value widens its whole block. Patching packs a block at a smaller width
   and stores the few items that do not fit separately, as exceptions.
3. Prediction (ESTIMATED): 64/1 about 3.23 GB (range 3.12 to 3.35), against 3.645 for `bp128_skip`. Arithmetic for blocks= about 2.60 GB (2.49 to
   2.72): gaps about 1.09 GB (OptPFD gaps measured near 1.10 GB with 4-byte headers), values about 1.37 GB (7.3 bits; 32-value patched chunks
   cost about 7.11), skip entries 0.117 GB, and about 0.03 GB because exceptions are stored more simply than in OptPFD. superblocks= 0.631 GB.
   32/1 about 3.51 GB, 128/1 about 3.03 GB.
   Replay: A median about 680 us = 1.60 x dense SIMDBP (range 560 to 850), C about 295 us = 1.13 x (240 to 370). Expected to miss at A,
   because a read still decodes at least one block of 128 to get about 4 postings; it is run for breadth and as a reference.
4. What changes, against `bp128_skip`: how a block is packed, and a faster reader for short last blocks. Everything else stays.
   Superblock level: byte for byte that of `bp128_skip` (chunk entries with the first posting block, superblock numbers, maxima, no counts).
   Document level (`blocks`), per term, empty term = 0 bytes:
   - u32 number of postings, then one 10-byte skip entry per block: u32 last document, u32 offset of the block's payload, u8 for the gaps, u8 for
     the values. In each of these two bytes the low 5 bits are the packing width b and the top bit says "this part has exceptions";
   - one payload per block: the gap part, then the value part. The items are the gaps minus 1 (first gap as in `bp128_skip`, so document 0 must
     work) and the values. A part is the low b bits of all its items (full blocks: plain `BitPacker4x::compress`; the short last block: plain bit
     stream, least significant bit first, filled up to a whole byte). If the top bit is set it is followed by u8 e = number of exceptions, u8 h =
     bits of the largest (item >> b), e index bytes in rising order, and the e values (item >> b) at h bits each, filled up to a whole byte.
   - The encoder tries every b from 0 to the width of the largest item and keeps the one with the fewest bytes for that part; on a tie it takes the
     larger b (fewer exceptions).
   The two reads:
   - All superblock maxima: the superblock level only, exactly as the `bp128_skip` reader does it (the public `Timed::maxima` of
     `readers/sb_containers_simd.rs`; `sb_containers::Reader.read_maxima` for the counting reader).
   - One superblock: binary search for the chunk entry and test the superblock's bit, so an empty one stops there. Search the skip entries from the
     entry's posting block for the first block whose last document is at or after the superblock's first one. Decode that block: unpack b bits, add
     item >> b << b at the exception places, THEN sum up the gaps, then the values the same way. Go on to the next block only while the superblock may
     continue. Keep the last decoded block in the State. A payload ends where the next entry's payload starts, or at the end of the level.
   In the timed reader decode the short last block with unaligned 8-byte loads and masks instead of bit by bit. That changes the reader as well
   as the bytes, so the report must not credit a time difference against `bp128_skip` to patching alone.
   Unit tests: lists of 1, 127, 128, 129 and 256 postings; document 0; the last document of the collection; 128 consecutive documents (b = 0, no
   exceptions); one gap over 1 million among gaps of 1; one value 255 among values of 1; blocks with exceptions in the first and the last place;
   exceptions in a short block; a superblock spread over two blocks; no part larger than plain packing at the full width; timed against counting reader.
5. Measurement: total, blocks= and superblocks= bytes and round trip at 32/1, 64/1, 128/1; replay medians and p99 at A and C, with maxima and
   superblock medians apart. Baselines: dense SIMDBP first, `bp128_skip` (3,926,821,600 / 3,645,009,001 / 3,441,398,732 B; blocks= 3,013,989,921;
   708.21 / 304.96 us), `pef` at 64/1 (3.152 GB, 915 / 559 us, no directory), and `sb_containers_nibbles` (3.201 GB, 396 / 210 us).
6. Success: round trip on all terms, both readers pass the frozen checks, superblocks= equals 912,831,679 / 631,019,080 / 427,408,811 B, blocks= the
   same at every S and below 3,013,989,921. The row is useful whether it fits or not. A second round is earned only below 3.20 GB at 64/1, or
   at most 1.10 x at both configs. Stop if a round trip fails or blocks= is not smaller than that of `bp128_skip` (a bug, since the encoder
   can always choose the full width).
7. Run time: `bp128_skip` took 3 min; trying all widths adds encode time. Plan 10, hard limit 30.

### Task 20261226-06
id: 20261226-06
expected_minutes: 6
hard_limit_minutes: 18
geometry: 64/1

Format name to register: `sb_containers_res_simd`. Job: `bs1_bench --format sb_containers_res_simd --sb 64`, then the replay at 64/1.

1. Question: does `sb_containers_res` (3.123 GB, 637 / 321 us) miss the time target because of its layout, or only because its document reader is
   scalar?
2. Hypothesis and mechanism: mostly the reader. Its superblock maxima already use the tuned pass (88 us); the document reads take 548 us at A,
   against 307 us for the vectorised reader of `sb_containers_nibbles`, which does similar work per chunk and per value. Subtracting from the
   maximum is one extra instruction for 8 or 16 values. The stored widths are the real extra cost, because they skip one-document superblocks and
   have to be lined up with the ranks first.
3. Prediction (ESTIMATED): size exactly 3,122,937,041 B at 64/1. Document reads at A about 370 us (320 to 430), C about 150 us (125 to 185).
   With 88 us of maxima: A median about 458 us = 1.08 x dense SIMDBP (range 410 to 520), C about 238 us = 0.91 x (213 to 273).
4. What changes: only the timed document reader. `src/bs1/formats/sb_containers_res_simd.rs` delegates encode and both decodes to
   `SbContainersRes`, so the bytes are identical ON PURPOSE, as `sb_containers_simd` did for `sb_containers`; it is not a redundant format. The
   counting reader delegates to that of `sb_containers_res`, with `format()` returning the new format.
   The two reads:
   - All superblock maxima: the public `Timed::maxima` of `readers/sb_containers_simd.rs`, as now.
   - One superblock: binary search for the chunk entry; on entering a chunk one pass over its counts and 4-bit widths gives, per rank, the
     container offset, the width and the first bit of the residuals; then one container, k residuals, value = maximum - residual.
   Suggested, with AVX2 and BMI2:
   - Entering a chunk: turn the packed widths into bytes. For each 8 ranks, make a byte mask of the counts that are not 0 (2 or more documents),
     spread the next width bytes onto those ranks with `pdep`, and advance by the number of ranks in the mask; the others get width 0. Widths and
     counts are then lined up, and the running sums can follow the method in `sb_containers_nibbles`.
   - Values: spread 8 residuals of w bits to 8 bytes with `pdep`, then subtract them from the repeated maximum byte (a residual never exceeds
     the maximum, so no borrow). One 8-byte load holds 8 residuals after a shift of up to 7 bits only for w up to 7; w = 8 needs its own case.
   - Place the values with the `pshufb` table method of `sb_containers_simd`. One document: add weight x maximum without touching the stream.
   Check the CPU features at run time around a whole pass, keep a scalar path with the same answers, and keep all loads inside the padding.
   Unit tests: same bytes as `sb_containers_res`; every width 0 to 8 at every start bit 0 to 7; one-document superblocks before, between and after
   others; an odd number of widths; maximum 255 with minimum 1; superblocks of all S documents; chunks of 31, 32 and 256 superblocks; fast path
   against scalar path.
5. Measurement: total bytes and round trip at 64/1; replay medians and p99 at A and C, with maxima and superblock medians apart. Baselines:
   dense SIMDBP first, then `sb_containers_res` (636.77 / 320.90 us, document reads 548.09 / 231.89), then `sb_containers_nibbles` (3.201 GB,
   396.19 / 209.66 us, document reads 306.69 / 121.59).
6. Success: at most 1.10 x at A and C, which shows that residual values in containers can be read inside the budget. Failure: above 1.16 x at A,
   which puts the cost on the stored widths and residuals rather than on scalar code. In between: borderline. Stop if the size differs by one
   byte from `sb_containers_res`, or the replay's hash differs from the other layouts: that is a bug.
7. Run time: about 1 to 2 min for the bench at one geometry plus 1 to 3 min of replay; plan 6, hard limit 18.

## Reports

### Report 20261226-04
id: 20261226-04
branch: exp/20261226-04
commit: cd966d1
format: sb_containers_nibbles_implied

**What it stores.** The same as `sb_containers_nibbles`, except that a superblock with one document stores no value: that value is the superblock maximum, which the superblock level already has. The superblock level differs only in its offsets into the document level. The document level has, per chunk of 256 superblocks: all containers (which documents are present), then the low 4 bits of each stored value, then the high bits at 0 to 4 bits each, depending on the superblock maximum.

**Tests.** Gate PASS. The gate log leaves out the reader tests; they ran separately (`20261226-04.readers.log`) and all passed: 30 reader unit tests, including this reader's 4, and the 10 frozen reader checks. The format's own 3 unit tests passed in the gate.

**Job.** DONE, rc 0, 4 min 0 s. Size step 192.3 s, timing step ok (44 s).

##### Size (all 28,638 terms, 1,500,950,638 postings)
| geometry | total bytes | blocks= | superblocks= | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 3,344,233,318 | 1,969,077,563 | 1,375,155,755 | 17.8246 | yes |
| 64/1 | 3,085,265,915 | 2,106,374,833 | 978,891,082 | 16.4443 | yes |
| 128/1 | 2,903,358,809 | 2,221,327,341 | 682,031,468 | 15.4748 | yes |

- Smaller than `sb_containers_nibbles` by 169,709,245 / 115,259,166 / 75,563,027 B (4.83 / 3.60 / 2.54 %).
- Smaller than `sb_containers_res` by 41,024,444 / 37,671,126 / 32,770,701 B.

##### Replay at 64/1 (lab replay, kept terms only; 6,980 queries, 3 repeats)
| config | median us | p99 us | ns per decoded number | dense SIMDBP median us | x dense SIMDBP | within +10 % | maxima / superblock median us |
|---|---|---|---|---|---|---|---|
| A | 397.27 | 801.15 | 0.285 | 425.30 | 0.934 | yes | 87.18 / 309.04 |
| C | 210.54 | 439.33 | 0.204 | 260.30 | 0.809 | yes | 86.36 / 123.16 |

`sb_containers_nibbles` had medians 396.19 (A) and 209.66 (C), so this is 0.3 % and 0.4 % slower, measured in separate runs.

##### How the readers find their bytes
- All superblock maxima: reads only the superblock level, with the existing `sb_containers` (counting) and `sb_containers_simd` (timed) code.
- One superblock: binary search for the chunk entry; running sums over its counts and maxima then give the container and the low and high bits. For one document it reads one container byte and takes the maximum as the value.

##### Surprises and open points
- All success criteria in the task are met: round trips, reader checks, `superblocks=` bytes, both time ratios, and at least 2 % saved at 64/1. Sizes and medians are inside the predicted ranges.
- Skipping the values of single documents gave no measurable speedup; document reads were slightly slower than the parent's (309.04 against 306.69 us at A, 123.16 against 121.59 at C). The cause was not measured.
- It is smaller than `sb_containers_res` at all three geometries, so residuals show no size gain in this comparison. The two also differ in the 4-bit split, so this is not a clean test of residuals.
- Not measured: the number of one-document superblocks, and replay time at 32/1 and 128/1.
- Outside the gate, the implementation turn saw `parses_and_rejects` in `examples/codec_lab.rs` fail (its expected codec list lacks `SimdBp256`). That file was not touched, and the failure is still open.

### Report 20261226-05
id: 20261226-05
branch: exp/20261226-05
commit: c2973e6
format: pfor128_skip

##### What it stores
`bp128_skip` with patched blocks. Each term's postings are cut into blocks of 128: the document gaps (minus 1), then the values. Each part is bit-packed at the width that costs the fewest bytes; the few items that do not fit are stored after it as exceptions (place and high bits). Each block has a 10-byte skip entry: last document, payload offset, and one byte per part (width, "has exceptions" bit). The superblock level is that of `bp128_skip`, byte for byte.

##### Tests and job
- Main gate: PASS, 334 passed, 0 failed, 1 ignored (opt-in stress test). It skips the reader tests by design.
- Reader tests, run separately (`20261226-05.readers.log`): 39 passed, 0 failed, including the frozen checks (8 + 2).
- Job: DONE, rc 0, 3 min 0 s. Timing step: ok.

##### Size (summary.json; all 28,638 terms, 1,500,950,638 postings)
| geometry | total bytes | blocks bytes | superblocks bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 3530650162 | 2617818483 | 912831679 | 18.8182 | yes, 0 failures |
| 64/1 | 3248837563 | 2617818483 | 631019080 | 17.3162 | yes, 0 failures |
| 128/1 | 3045227294 | 2617818483 | 427408811 | 16.2309 | yes, 0 failures |

##### Replay time at 64/1 (lab replay, kept terms only)
| config | median us/query | p99 us/query | ns per decoded number | x dense SIMDBP | within +10 % |
|---|---|---|---|---|---|
| A | 786.97 | 1482.64 | 0.401 | 1.850 | no |
| C | 330.05 | 630.04 | 0.268 | 1.268 | no |

##### How the readers find their bytes
- All superblock maxima: walks the chunk entries to each chunk's numbers and maxima; the `sb_containers_simd` pass, called unchanged.
- One superblock: chunk entry and occupied bit (empty stops here), then a skip-entry search from the chunk's first block; decodes that whole block, keeps it for the next read, and goes on to the next block if the superblock may continue.

##### Against the task
- Success conditions met: round trip, reader checks, `superblocks=` equal to the three given numbers, `blocks=` equal at every S and below `bp128_skip`. Size at 64/1 and both times are inside the predicted ranges, but both times are slower than the point predictions (680 and 295 us).
- Second-round bar not met: 3.249 GB at 64/1 (bar: below 3.20 GB, or at most 1.10 x at both configs).
- Against `bp128_skip` at 64/1: 10.9 % smaller (`blocks=` 13.1 % smaller), but slower: median +11.1 % (A) and +8.2 % (C). The loss is in the superblock reads: median 713.45 us (A) and 256.67 us (C), against 637.17 and 234.51; the maxima take 73.15 and 72.19 us.
- That slowdown is not patching alone: full blocks now unpack, patch, then sum the gaps with SSE2, instead of the `bitpacking` crate's combined unpack-and-sum. The shares were not measured.
- The task assumed `bp128_skip` decodes short blocks bit by bit. It already used 8-byte loads on a padded copy; the new reader only saves the copy.
- Unfinished: nothing in the task; only 64/1 was timed, as planned. Outside the gate, the `codec_lab` example's own test failed during implementation (expects two codecs; the program always adds SimdBp256). It does not use bs1 code and was left alone.

### Report 20261226-06
id: 20261226-06
branch: exp/20261226-06
commit: b43ee47
format: sb_containers_res_simd

##### What it stores
Exactly the bytes of `sb_containers_res`, on purpose; only the timed document reader is new (AVX2 and BMI2 instead of scalar).
Superblock level: per chunk of 256 superblocks, the occupied superblock numbers, their maxima and their document counts.
Document level: per superblock a container (one offset byte per document, or a bitmap from S/8 documents on), then a 4-bit
width per superblock with 2 or more documents, then the residuals (superblock maximum - value) at that width.

##### Tests and job
- Main gate: PASS, 330 passed, 0 failed, 1 ignored (opt-in stress test). It skips the reader tests by design.
- Reader tests, run separately (`20261226-06.readers.log`): 41 passed, 0 failed (31 unit, frozen checks 8 + 2). Five are new; they check the fast and scalar paths against the postings.
- Job: DONE, rc 0, 2 min 1 s. Timing step: ok.

##### Size (summary.json; all 28,638 terms, 1,500,950,638 postings)
| geometry | total bytes | blocks bytes | superblocks bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 64/1 | 3122937041 | 2144045959 | 978891082 | 16.6451 | yes, 0 failures |

##### Replay time at 64/1 (lab replay, kept terms only)
| config | median us/query | p99 us/query | ns per decoded number | x dense SIMDBP | within +10 % | maxima / document reads, median us |
|---|---|---|---|---|---|---|
| A | 435.67 | 901.12 | 0.315 | 1.024 | yes | 89.42 / 344.43 |
| C | 236.57 | 507.74 | 0.230 | 0.909 | yes | 88.57 / 146.19 |

##### How the readers find their bytes
- All superblock maxima: walks the chunk entries to each chunk's numbers and maxima; the `sb_containers_simd` pass, called unchanged.
- One superblock: binary search for the chunk entry; one pass over the chunk's counts and widths gives each container's offset and first residual bit; then reads that container and its residuals.

##### Against the task
- Success bar met (at most 1.10 x at A and C). Size equals `sb_containers_res` to the byte; replay hashes equal those of the other layouts. Both medians and both document-read times are inside the predicted ranges.
- Against `sb_containers_res` (636.77 / 320.90 us): median 32 % lower at A, 26 % at C; document reads 37 % lower at both. So at this size the scalar reader, not the layout, caused the miss.
- Against `sb_containers_nibbles` (3.201 GB, 396.19 / 209.66 us): 2.4 % smaller, but 10 % (A) and 13 % (C) slower.
- Different from the task's suggestion: bitmap superblocks place residuals with `pdep` directly, not with the `pshufb` table. The two were not compared.
- The dense SIMDBP times (425.30 / 260.30 us) are the stored baseline, not rerun in this job. Only 64/1 was measured, as planned. Nothing unfinished.

## Decisions

### Decision 20261226-04
id: 20261226-04
decision: KEEP
reason: gate PASS, all rows round-trip yes, timing ok; 3.085 GB at 64/1 (0.082 x dense SIMDBP), A 397.27 us (0.934 x), C 210.54 us (0.809 x), lab replay, kept terms only: smallest timed layout that fits
claim: provisional

### Decision 20261226-05
id: 20261226-05
decision: KEEP
reason: gate PASS, all rows round-trip yes, timing ok; 3.249 GB at 64/1 (0.087 x dense SIMDBP), A 786.97 us (1.850 x), C 330.05 us (1.268 x), lab replay, kept terms only: misses the target, kept as patched blocks plus our superblock level
claim: provisional

### Decision 20261226-06
id: 20261226-06
decision: KEEP
reason: gate PASS, round trip yes, timing ok, bytes equal sb_containers_res on purpose; 3.123 GB at 64/1 (0.083 x dense SIMDBP), A 435.67 us (1.024 x), C 236.57 us (0.909 x), lab replay, kept terms only: fits, but larger and slower than 20261226-04
claim: provisional
