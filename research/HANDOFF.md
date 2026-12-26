# HANDOFF

Three sections, written by the orchestrator (orch/run_night.sh) and the planner. `## Queue` holds up to
3 task blocks, each headed `### Task <id>`, written by the planner in one task turn and run in order by the
coder. The coder's reports are copied into `## Reports` (`### Report <id>`) by the orchestrator. In one review turn
the planner writes one `### Decision <id>` block per reviewed task into `## Decisions`. The orchestrator reads the
`key: value` lines exactly as shown, so keep them at the start of a line. Before a new queue is written, the
orchestrator copies this whole file to `handoffs/<id>.md` for every task of the old queue.

## Queue

### Task 20261226-01
id: 20261226-01
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format name to register: `sb_containers_res`. Job: `bs1_bench --format sb_containers_res --sb 32,64,128`, then the replay at 64/1.

1. Question: how many bytes and how much replay time does Parker's residual idea (store the superblock maximum minus the value) cost
   or save when the values sit in per-superblock containers?
2. Hypothesis and mechanism: `sb_containers_packed` stores every value of a superblock at the width of the maximum. The residual
   r = maximum - value lies between 0 and maximum - minimum, so it needs fewer bits whenever the smallest value is not small. Its width
   cannot be derived from the maximum, so it has to be stored. A superblock with one document always has r = 0, so it needs neither a
   width nor a value. Two effects are mixed here on purpose, because the second follows from the first: residuals in superblocks with
   several documents, and free values in superblocks with one.
3. Prediction (ESTIMATED; the share of one-document superblocks is an uncounted "about half" from an earlier task text):
   64/1 about 3.07 GB (range 3.02 to 3.13), against 3.191 GB for `sb_containers_packed`. Arithmetic: about 348 M occupied superblocks;
   half of them drop a value of about 6 bits (-135 MB), the other half pay a 4-bit width (+87 MB), and 0.3 to 0.7 bits are saved on each
   of the other 1.33 G values (-50 to -116 MB). 32/1 about 3.31 GB (3.25 to 3.42), 128/1 about 2.90 GB (2.86 to 2.96).
   Replay at 64/1: A median about 520 us = 1.22 x dense SIMDBP (range 480 to 580), C about 265 us = 1.02 x (240 to 300).
4. What changes: only the values, against `sb_containers_packed`. The superblock level is that of `sb_containers`, byte for byte apart
   from the offsets into the document level. One body per chunk of 256 superblocks in the document level, in this order:
   - the containers, unchanged;
   - one 4-bit width (0 to 8) for each superblock with 2 or more documents, in superblock order, two per byte, low half first, filled up
     to a whole byte. The width is the number of bits of (maximum - smallest value); 0 if all values are equal;
   - one bit stream, least significant bit first, with r of every posting of those superblocks in document order, no padding between
     superblocks, filled up to a whole byte at the end of the chunk. Superblocks with one document appear in neither list.
   The two reads:
   - All superblock maxima: the superblock level only, never the document level. The bytes this read touches are those of
     `sb_containers`, so the timed reader calls the public `Timed::maxima` of `readers/sb_containers_simd.rs` (keep its State inside
     yours) and the counting reader calls `sb_containers::Reader.read_maxima`. Do not edit those files.
   - One superblock: binary search for the chunk entry; on entering a chunk, read its numbers, maxima, counts and widths once and build,
     per rank, the container offset, the first bit, the width, the count and the maximum (as `ChunkState::load` in
     `readers/sb_containers_packed.rs`). Then read one container and its run of the bit stream; value = maximum - r. One document:
     value = maximum, with no stream read.
   What stays fixed: containers, counts, chunk size, and the scalar style of the document reader in `sb_containers_packed`, so that the
   document-read times are comparable. No AVX2 in the document reader.
   Unit tests: one-document superblocks; all values equal (width 0); maximum 255 with minimum 1 (width 8); an odd number of widths;
   chunks of 31, 32 and 256 occupied superblocks; first and last superblock of a chunk; a hand-written byte example; `blocks` length
   recomputed from the postings alone.
5. Measurement: total, blocks= and superblocks= bytes and round trip at 32/1, 64/1, 128/1; replay medians and p99 at 64/1, A and C.
   Baselines: dense SIMDBP (37.488 GB, 425.3 / 260.3 us), `sb_containers_simd` (3.456 GB, 326 / 181 us, smallest that fits) and
   `sb_containers_packed` (3.191 GB, 748 / 491 us). Compare the document reads through superblock_median_us (429.39 at A, 173.52 at C for
   packed), not through the whole query, because packed was timed with the slow scalar maxima pass (316 us against 87).
6. Success: round trip on all terms, both readers pass the frozen checks, and superblocks= equals 1,375,155,755 / 978,891,082 /
   682,031,468 B. It is a size win if 64/1 is at most 3.13 GB (2 % under packed), and it fits if both ratios are at most 1.10.
   Failure of the idea: 64/1 at or above 3.191 GB. Stop if a round trip fails, or if the document level cannot be read as described.
7. Run time: about 10 min (packed took 3 min of bench plus the replay); hard limit 30 min.

### Task 20261226-02
id: 20261226-02
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format name to register: `sb_containers_nibbles`. Job: `bs1_bench --format sb_containers_nibbles --sb 32,64,128`, then the replay at 64/1.

1. Question: can splitting each value into its low 4 bits and its high bits (Parker's high/low idea) keep the size of
   `sb_containers_packed` and be read fast enough to fit the time target?
2. Hypothesis and mechanism: an earlier split predicted the high half from the superblock maximum and stored corrections; that cost 7.80
   bits per value at 64/1 (`sb_high_nibble`, 20261215-07), more than the 6.59 of `sb_containers_packed`, so its size is already known to
   lose. The maximum can be used as a bound instead: no high half can exceed the maximum's high half. Low halves then take 4 bits each at
   a fixed place (posting number x 4 bits), and high halves take width(maximum >> 4) bits, 0 to 4. The sum equals width(maximum) whenever
   the maximum is 16 or more, so almost no bytes are lost, and both parts unpack with few instructions.
3. Prediction (ESTIMATED): 64/1 about 3.198 GB (range 3.192 to 3.215), that is 1 to 24 MB above packed, from superblocks with a maximum
   under 16, which now pay 4 bits, plus up to one more byte of rounding per chunk. 32/1 about 3.51 GB, 128/1 about 2.98 GB.
   Replay at 64/1: A median about 430 us = 1.01 x dense SIMDBP (range 380 to 500), C about 230 us = 0.88 x (205 to 265). Arithmetic for
   A: 87 us of maxima plus about 340 us of document reads, between the tuned plain-byte reader (238) and the scalar packed one (429).
4. What changes: only the values, against `sb_containers_packed`. The superblock level is that of `sb_containers`, byte for byte apart
   from the offsets into the document level. One body per chunk of 256 superblocks in the document level, in this order:
   - the containers, unchanged;
   - the low halves (value & 15) of all postings of the chunk in document order, two per byte, low half of the byte first, filled up to
     a whole byte;
   - one bit stream, least significant bit first, with (value >> 4) of the same postings at width(maximum of their superblock >> 4)
     bits each, no padding between superblocks, filled up to a whole byte. A superblock with a maximum under 16 has nothing here.
   The two reads:
   - All superblock maxima: the superblock level only, through the public `Timed::maxima` of `readers/sb_containers_simd.rs` (keep its
     State inside yours); the counting reader calls `sb_containers::Reader.read_maxima`. Do not edit those files.
   - One superblock: binary search for the chunk entry; on entering a chunk, read its numbers, maxima and counts once and build, per rank,
     the container offset, the number of postings before it (which gives the place of the low halves) and the first bit and width of the
     high halves. Then read one container, k low halves and k high halves, and join them as low | high << 4.
   The document reader is meant to be fast, unlike the scalar one of packed. Suggested: unpack 16 low halves at once with AVX2/SSE masks
   and an interleave, spread 8 high halves at once with the BMI2 instruction `pdep`, join them into a small buffer of k value bytes, and
   place the buffer with the `pshufb` table method of `sb_containers_simd` (its helpers are private and frozen, so copy them into your own
   file and say so). Check the CPU features at run time and keep a scalar path that gives the same answers. Loads must stay inside
   the level plus its padding.
   Unit tests: maxima 1, 15, 16, 127, 255; an odd number of postings before a superblock; superblocks of 1 and of all S documents; chunks
   of 31, 32 and 256 occupied superblocks; the fast path against the scalar path; a hand-written byte example; `blocks` length recomputed
   from the postings alone.
5. Measurement: total, blocks= and superblocks= bytes and round trip at 32/1, 64/1, 128/1; replay medians and p99 at 64/1, A and C.
   Baselines: dense SIMDBP (37.488 GB, 425.3 / 260.3 us), `sb_containers_simd` (3.456 GB, 326 / 181 us, smallest that fits) and
   `sb_containers_packed` (3.191 GB, 748 / 491 us, scalar). A faster time than packed mixes layout and reader effort; the report must say
   so, because a fast reader for packed itself does not exist yet.
6. Success: round trip on all terms, both readers pass the frozen checks, superblocks= equals 1,375,155,755 / 978,891,082 / 682,031,468 B,
   and both ratios are at most 1.10 at no more than 3.215 GB. It would then be the smallest timed layout that fits, about 0.26 GB
   under the present one. Failure: A above 1.16 x, or a size above 3.25 GB. Between 1.04 and 1.16 x counts as borderline. Stop if a round
   trip fails; if the fast path cannot be made correct, submit the scalar path and say so.
7. Run time: about 10 min; hard limit 30 min.

### Task 20261226-03
id: 20261226-03
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format name to register: `bp128_skip`. Job: `bs1_bench --format bp128_skip --sb 32,64,128`, then the replay at 64/1.

1. Question: what do the size and the replay time look like for an ordinary compressed inverted index, made of blocks of 128 postings
   with bit-packed document gaps and values and one skip entry per block?
2. Hypothesis and mechanism: at block size 1 the block maxima are the postings, so this is the plain reference the other layouts should be
   judged against (open question 10b), and the fast posting codecs have no timed row. Packing 128 gaps at the width of the largest one is
   very fast to decode, but one jump widens 127 other gaps, and one read decodes a whole block of 128 to get about 4 postings.
3. Prediction (ESTIMATED): 64/1 about 3.79 GB (range 3.55 to 4.05). Arithmetic: gaps about 8.5 bits per posting (patched packing took
   about 5.9, interpolative 5.04) = 1.59 GB; values about 7.7 bits = 1.44 GB; skip entries 10 bytes x 11.74 M blocks = 0.12 GB; superblock
   level 978.9 MB minus the counts (347.9 MB) = 0.63 GB. 32/1 about 4.07 GB, 128/1 about 3.58 GB.
   Replay at 64/1: A median about 600 us = 1.41 x dense SIMDBP (range 480 to 760), C about 300 us = 1.15 x (250 to 380). Expected to miss
   the target and to be larger than the containers; it is run as a reference, for breadth.
4. What changes: a new layout; nothing is shared with the containers except the superblock numbers and maxima.
   Document level (`blocks`), per term, empty term = 0 bytes:
   - u32 number of postings; the number of blocks follows from it (128 postings each, the last one may be shorter);
   - one 10-byte skip entry per block: u32 last document, u32 offset of the block's payload, u8 gap width, u8 value width;
   - the payloads: gaps minus 1 (consecutive documents cost 0 bits) at the gap width, then the values at the value width, each width
     being that of the block's largest item. The block before gives the starting document; the first block of a term starts from
     "none", so document 0 must work. Full blocks: the `bitpacking` crate already used by `src/bp128.rs` (`BitPacker4x`,
     `compress_strictly_sorted` and its inverse for documents, plain `compress` for values). The short last block: the same widths, plain
     bit stream, least significant bit first, each part filled up to a whole byte.
   Superblock level: the format of `sb_containers` without the count bytes: u16 number of chunks; 11-byte entries (u16 chunk number,
   u8 occupied superblocks - 1, u32 offset of the chunk's body, u32 number of the first posting block that reaches into this chunk);
   then per chunk the superblock numbers (list, or 32-byte bitmap from 32 on) and the maxima.
   The two reads:
   - All superblock maxima: the superblock level only. The entry size and body start are those of `sb_containers`, and the maxima pass does
     not use counts, so the timed reader should be able to call the public `Timed::maxima` of `readers/sb_containers_simd.rs` unchanged;
     check that (its 8-byte loads need the padding after the last maximum, and its scalar fallback must not touch counts either). If it
     does not hold, write your own pass. Do not edit that file.
   - One superblock: binary search for the chunk entry and test the superblock's bit, so an empty one stops there. Then search the skip
     entries, starting at the entry's posting block, for the first block whose last document is at or after the superblock's first one;
     decode that block (and the next ones while the superblock continues) and keep the documents inside the superblock. Keep the last decoded
     block in the State, so that a second read in the same block decodes nothing. No earlier block is decoded.
   Unit tests: lists of 1, 127, 128, 129 and 256 postings; document 0; the last document of the collection; a run of 128 consecutive
   documents (gap width 0); a superblock spread over two and, at 128/1, over a block boundary in its middle; a gap over 1 million;
   maximum 255; the timed reader against the counting one.
5. Measurement: total, blocks= and superblocks= bytes and round trip at 32/1, 64/1, 128/1; replay medians and p99 at 64/1, A and C.
   Baselines: dense SIMDBP (37.488 GB, 425.3 / 260.3 us), `sb_containers_simd` (3.456 GB, 326 / 181 us) and `pef` (3.152 GB, 915 / 559 us,
   scalar reader, no directory). blocks= must be the same at all three S, because the document level does not depend on S.
6. Success: round trip on all terms, both readers pass the frozen checks, blocks= equal at every S. The result is useful whether it
   fits or not. The family earns a second round only if it is under 3.456 GB, or at most 1.10 x at both configs under 3.8 GB. Stop if a
   round trip fails.
7. Run time: about 10 min; hard limit 30 min.

## Reports

### Report 20261226-01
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

### Report 20261226-02
id: 20261226-02
branch: exp/20261226-02
commit: 14ab971
format: sb_containers_nibbles

##### What it stores
- Superblock level: as in `sb_containers` (superblock numbers, maxima and document counts per chunk of 256 superblocks); only the offsets into the document level differ.
- Document level, per chunk: the containers (which documents), then the low 4 bits of every value, two per byte, then one bit stream with the high bits of every value.
- High bits take 0 to 4 bits each: the width of (superblock maximum >> 4). That width is not stored; it follows from the maximum.

##### Tests and job
- Unit-test gate: PASS. It skips the reader tests, which run separately: all passed (21 lib, 8 access, 2 access_timed), including this reader's 4 (fast path against scalar path, all widths and counts).
- Job: DONE, rc 0, 4 min 0 s. Timing step: ok.

##### Size (bp_spladev3, 28638 terms, 1500950638 postings, 0 round-trip failures)
| geometry | total bytes | blocks | superblocks | bits/posting | round trip | against sb_containers_packed |
|---|---|---|---|---|---|---|
| 32/1 | 3513942563 | 2138786808 | 1375155755 | 18.7292 | yes | +14.8 MB (+0.42 %) |
| 64/1 | 3200525081 | 2221633999 | 978891082 | 17.0587 | yes | +9.4 MB (+0.30 %) |
| 128/1 | 2978921836 | 2296890368 | 682031468 | 15.8775 | yes | +5.8 MB (+0.20 %) |

##### Replay time at 64/1 (lab replay, kept terms only)
| config | median us/query | p99 us/query | ns per decoded number | x dense SIMDBP | within +10 % |
|---|---|---|---|---|---|
| A | 396.19 | 799.91 | 0.284 | 0.932 | yes |
| C | 209.66 | 434.62 | 0.203 | 0.805 | yes |

##### How the readers find their bytes
- All superblock maxima: walks the chunk entries of the superblock level only, using the existing `sb_containers_simd` maxima reader.
- One superblock: binary search for the chunk entry, running sums over the chunk's counts and maxima (once per chunk) give the container, low-half and high-half positions, then only those three pieces are read.

##### Notes
- Every success criterion in the task is met: superblock bytes equal the three expected values, 64/1 is under 3.215 GB, both ratios are under 1.10. Size and both medians are inside the predicted ranges.
- Against `sb_containers_simd` at 64/1 (3455593380 B, 325.52 / 180.51 us): 255 MB (7.4 %) smaller, but 22 % slower on A and 16 % slower on C.
- The gain over `sb_containers_packed` (748.44 / 490.60 us) mixes layout and reader effort: packed has only a scalar reader. About 229 us of it, on both A and C, is the maxima part, whose bytes have the same layout in both formats. No fast reader for packed exists, so this run does not show that the split itself is faster.
- The timed fast path needs AVX2, BMI2 and POPCNT; the scalar fallback gives the same answers in the tests but was not timed.
- Replay timing covers 64/1 only; 32/1 and 128/1 were not timed. Nothing in the task is left unfinished.

### Report 20261226-03
id: 20261226-03
branch: exp/20261226-03
commit: b61175f
format: bp128_skip

##### What it stores
An ordinary compressed inverted index. Each term's postings are cut into blocks of 128. A block holds the document gaps (minus 1),
then the values, each part bit-packed at the width of its largest item. Each block has a 10-byte skip entry: last document,
payload offset, two widths. Superblock level: that of `sb_containers` without the count bytes (superblock numbers and maxima in
chunks of 256 superblocks); each chunk entry also names the first posting block that reaches into the chunk.

##### Tests and job
- Main gate: PASS, 321 passed, 0 failed, 1 ignored (opt-in stress test). It skips the reader tests by design.
- Reader tests, run separately (`20261226-03.readers.log`): 30 passed, 0 failed, including the frozen checks (8 + 2).
- Job: DONE, rc 0, 3 min 0 s. Timing step: ok.

##### Size (summary.json; all 28,638 terms, 1,500,950,638 postings)
| geometry | total bytes | blocks bytes | superblocks bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 3926821600 | 3013989921 | 912831679 | 20.9298 | yes, 0 failures |
| 64/1 | 3645009001 | 3013989921 | 631019080 | 19.4277 | yes, 0 failures |
| 128/1 | 3441398732 | 3013989921 | 427408811 | 18.3425 | yes, 0 failures |

##### Replay time at 64/1 (lab replay, kept terms only)
| config | median us/query | p99 us/query | ns per decoded number | x dense SIMDBP | within +10 % |
|---|---|---|---|---|---|
| A | 708.21 | 1350.83 | 0.361 | 1.665 | no |
| C | 304.96 | 597.90 | 0.249 | 1.172 | no |

##### How the readers find their bytes
- All superblock maxima: walks the chunk entries to each chunk's numbers and maxima; the `sb_containers_simd` pass, called unchanged.
- One superblock: chunk entry and occupied bit (empty stops here), then a skip-entry search from the chunk's first block; decodes that whole block, keeps it for the next read, and goes on to the next block if the superblock may continue.

##### Against the task
- Success conditions met: round trip, reader checks, `blocks=` equal at every S. All sizes are 3-4 % below the point predictions; 64/1 and both times are inside the predicted ranges, A near its slow end (708 of 480-760 us).
- Second-round bar not met: 64/1 is 3.645 GB (bar: under 3.456 GB, or at most 1.10 x at both configs under 3.8 GB).
- Against `sb_containers_simd` (64/1, earlier run): 5.5 % larger, and 2.18 x (A) and 1.69 x (C) its median time.
- The time is in the superblock reads: median 637.17 us (A) and 234.51 us (C), against 70.33 and 69.62 us for the maxima.
- Known cost: a superblock running past a block's last document decodes the next block even if none of its postings are there; how often was not measured.
- Unfinished: nothing in the task. Only 64/1 was timed, as planned.

## Decisions

### Decision 20261226-01
id: 20261226-01
decision: KEEP
reason: round trip and timing ok; 3.123 GB at 64/1 (68.2 MB under packed), A 636.77 us (1.497 x dense SIMDBP), C 320.90 us (1.233 x), misses the time target (lab replay, kept terms only)
claim: provisional

### Decision 20261226-02
id: 20261226-02
decision: KEEP
reason: round trip and timing ok; 3.201 GB at 64/1, A 396.19 us (0.932 x dense SIMDBP), C 209.66 us (0.805 x), smallest timed layout that fits the time target (lab replay, kept terms only)
claim: provisional

### Decision 20261226-03
id: 20261226-03
decision: KEEP
reason: round trip and timing ok; 3.645 GB at 64/1, A 708.21 us (1.665 x dense SIMDBP), C 304.96 us (1.172 x), misses the time target, kept as an unpatched block-codec row (lab replay, kept terms only)
claim: provisional
