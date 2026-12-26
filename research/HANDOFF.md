# HANDOFF

Three sections, written by the orchestrator (orch/run_night.sh) and the planner. `## Queue` holds up to
3 task blocks, each headed `### Task <id>`, written by the planner in one task turn and run in order by the
coder. The coder's reports are copied into `## Reports` (`### Report <id>`) by the orchestrator. In one review turn
the planner writes one `### Decision <id>` block per reviewed task into `## Decisions`. The orchestrator reads the
`key: value` lines exactly as shown, so keep them at the start of a line. Before a new queue is written, the
orchestrator copies this whole file to `handoffs/<id>.md` for every task of the old queue.

## Queue

### Task 20261226-14
id: 20261226-14
expected_minutes: 5
hard_limit_minutes: 15
geometry: 64/1

Format name to register: `mask_tree_nibbles_simd`. Job: `bs1_bench --format mask_tree_nibbles_simd --sb 64`, then the timing replay at 64/1.

1. Question: can the bytes of `mask_tree_nibbles` (2.829 GB, the smallest timed layout) be read within 1.10 x dense SIMDBP's time?
2. Hypothesis and mechanism. The tree stores no counts, so a read must sum over the occupied superblocks of the chunk that it skips. The present loop
   in `avx2::read` does that one superblock at a time: load the root, load its leaves, count bits, look up the width, add. The containers
   reader has stored counts and sums many at once. Superblock reads take 440.25 us at A and 185.15 at C, against 309.04 and 123.16 for
   `sb_containers_nibbles_implied`. The running sum is the likely cause, but nobody has profiled it, so this task is also the test of that cause.
3. Prediction. Size: 2,828,507,763 B at 64/1, exactly. Superblock reads: A 440 to 360 us (range 330 to 430), C 185 to 155 us (140 to 182). Maxima pass:
   113 to 105 us (90 to 114). Whole query, 64/1: A median 465 us = 1.09 x dense SIMDBP (range 420 to 545), C 260 us = 1.00 x (230 to 296).
   ESTIMATED: the loop should get about 2 to 3 x cheaper, and its share of the time is unknown. This is close to a coin flip at A.
4. What changes and what stays fixed. Only the timed AVX2/BMI2 reader is new. Bytes are those of `mask_tree_nibbles`: delegate encode and both decoders, and
   test byte equality, as `sb_containers_simd` does. No stored totals, no new fields. Leave `mask_tree_nibbles` and its reader file as they are; copy
   what is needed into the new reader file (making a helper `pub(crate)` is fine).
   Do the work in this order, and stop when time runs short, because each step is useful alone:
   - Step 1, the running sum. Handle 8 superblocks per round while at least 8 are to be skipped, and the old loop for the rest. For 64/1: load 8 roots as
     one word, count bits per byte, and turn the counts into running sums (multiply by 0x0101010101010101); that gives where each superblock's
     leaves end (at most 64 in total). Count the bits of each leaf byte with a byte shuffle and form running sums over the leaf bytes, modulo 256.
     The document count of a superblock is the difference of two of those sums; it is right modulo 256 because a superblock has at most 128
     documents. Set a count of 1 to 0 (no value stored). Then stored += sum of counts, and bits += sum of count x width, with widths for 8 maxima from a
     shuffle table on the high half. This is a suggestion; another way to sum several superblocks per step is fine if the report describes it.
     32/1 and 128/1 may keep the old loop, but must stay correct.
   - Step 2, only after step 1 passes its tests: the maxima pass (113 us against 87 for the containers), for example the
     threshold of 64 occupied superblocks under which a chunk goes through the one-by-one loop. The replay reports maxima and superblock times
     separately, so the two steps can be told apart.
   How the two reads find their bytes (unchanged):
   - All superblock maxima: walk the chunk entries, expand the three mask levels to superblock numbers, pair them with the maxima after the masks.
     Never touches `blocks`.
   - One superblock: binary search the chunk entry, test the masks, rank = set bits before it; the sums over earlier roots, leaves and maxima
     give the places of its leaves, low halves and high halves; decode only that superblock's values. Nothing before its chunk is decoded.
5. Measurement and baseline: exact bytes and round trip on all terms at 64/1 (32/1 and 128/1 carry over by byte equality); replay medians and p99 at 64/1, A
   and C (lab replay, kept terms only), with the split into maxima and superblock reads. Compare with `mask_tree_nibbles` (553.86 / 298.82 us; maxima
   112.55 / 112.09, superblocks 440.25 / 185.15), with `sb_containers_nibbles_implied` (3,085,265,915 B; 397.27 / 210.54 us) and with dense SIMDBP (425.3 /
   260.3 us). Those times are from other builds, which differ by about 6 %, so a change under 6 % is no difference. Tests: fast path, scalar path and full
   decode agree at S = 32, 64 and 128 for skips of 0, 1, 7, 8, 9, 63 and 511 superblocks; 8 full superblocks in a row (512 documents, where the sums wrap
   modulo 256); superblocks with one document mixed with others; maxima below 16 and of 255; the last bytes of a level (no load past the 16 bytes of
   padding); reading a superblock twice. Reuse the test lists of the present reader.
6. Criteria. Success: bytes equal, round trip, at most 1.10 x at A and at C. Values from 1.04 to 1.16 are borderline because of build drift; say so. Partial:
   superblock reads at least 10 % faster at A but above 1.10 x; stored running totals (about +65 MB, estimated) are then the next step.
   Negative: superblock reads less than 6 % faster, which means the running sum is not the main cost; say what else the reader does per read.
   Stop: a byte difference to `mask_tree_nibbles` or a wrong replay hash that is not fixed within the task, or the hard limit.
7. Run time: 5 minutes expected for the job (the three-geometry job took 7), hard limit 15.

### Task 20261226-15
id: 20261226-15
expected_minutes: 8
hard_limit_minutes: 24
geometry: 32/1,64/1,128/1

Format name to register: `mix5_containers_tree`. Job: `bs1_bench --format mix5_containers_tree --sb 32,64,128`, then the timing replay at 64/1.

1. Question: if only the terms that queries use most are kept in the faster containers and all others go into the smaller mask tree, does the
   index stay near 2.83 GB and fit the time target?
2. Hypothesis and mechanism. Query traffic is concentrated: the busiest 5 % of terms (1,432) make up about 65 to 70 % of query term occurrences. In
   `mix5_t56_sbc` they bought 67 % (A) and 73 % (C) of the time gap between its two parents for 11 % of the size gap. Here the parents are much closer
   in size: `sb_containers_nibbles_implied` and `mask_tree_nibbles` are 256.8 MB apart at 64/1. They store maxima and values the same way, so
   only the position structure differs between the two sides.
3. Prediction. Size: the tree's total plus about 11 % of the gap plus at most 28,638 tag bytes. 64/1: 2.856 GB (range 2.845 to 2.885), 0.076 x dense SIMDBP,
   -7.4 % vs `sb_containers_nibbles_implied`. 32/1: 2.93 GB (2.90 to 2.98). 128/1: 2.88 GB (2.87 to 2.90). The range is wider upwards because the
   1 % T56 mix cost 1.7 x its predicted bytes.
   Replay 64/1: A 553.86 - 0.67 x 156.59 = 449 us = 1.06 x dense SIMDBP (range 430 to 500); C 298.82 - 0.73 x 88.28 = 234 us = 0.90 x (225 to 265).
   ESTIMATED by carrying over the shares of the other mix; the tag dispatch may add a few percent.
4. What changes and what stays fixed. The choice of layout per term is the only new thing. A term whose rank in `lab::query_traffic` is below `TOP_5` is
   encoded as `sb_containers_nibbles_implied`, every other term as `mask_tree_nibbles`. One tag byte per nonempty term, counted, as the last byte of
   `superblocks` (as in `mix1_t56_sbc`, so stored offsets stay valid); an empty term is 0 bytes. Both parents' bytes, the busy list, the cut-off and both
   parents' existing readers stay unchanged. Use the present `mask_tree_nibbles` reader; do not tune anything here.
   Follow `mix1_t56_sbc`, `mix5_t56_sbc` and `min_nibbles_pfor` for encoder, tag and reader dispatch.
   How the two reads find their bytes: read the tag once per term, then hand the bytes to that side's reader.
   - All superblock maxima: from the superblock level alone on both sides (chunk entries, then numbers or masks, then maxima).
   - One superblock: binary search that side's counted chunk entries, then counts (containers) or mask sums (tree) inside one chunk, then only that
     superblock's documents and values. No decoding from the term's start.
5. Measurement and baseline: exact bytes and round trip on all terms at 32/1, 64/1, 128/1; replay medians and p99 at 64/1, A and C (lab replay, kept terms
   only), split into maxima and superblock reads. Compare with dense SIMDBP (37.488 GB; 425.3 / 260.3 us), `sb_containers_nibbles_implied` (3,344,233,318 /
   3,085,265,915 / 2,903,358,809 B; 397.27 / 210.54 us) and `mask_tree_nibbles` (2,881,354,759 / 2,828,507,763 / 2,880,282,618 B; 553.86 / 298.82 us).
   Tests: both sides forced on the parents' edge lists, stored bytes equal to the parent's plus the tag, the cut-off at rank 1,431 / 1,432, terms not in
   the table, an empty term, a bad tag, and both readers on both sides. State in the report that the busy list comes from the held-in
   half of the same queries that the replay runs.
6. Criteria. Success: round trip, at most 3.024 GB at 64/1 (2 % under the smallest that fits) and at most 1.10 x at A and C. From 1.04 to 1.16 is borderline
   because of build drift; say so. Partial: the size holds but A is above 1.10 x; report how much of the parents' time gap was closed.
   Negative: less than 40 % of the time gap closed at A. Stop: a failing round trip that is not fixed within the task, or the hard limit.
7. Run time: 8 minutes expected for the job, hard limit 24.

## Reports

## Decisions
