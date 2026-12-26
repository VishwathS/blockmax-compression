# HANDOFF

Three sections, written by the orchestrator (orch/run_night.sh) and the planner. `## Queue` holds up to
3 task blocks, each headed `### Task <id>`, written by the planner in one task turn and run in order by the
coder. The coder's reports are copied into `## Reports` (`### Report <id>`) by the orchestrator. In one review turn
the planner writes one `### Decision <id>` block per reviewed task into `## Decisions`. The orchestrator reads the
`key: value` lines exactly as shown, so keep them at the start of a line. Before a new queue is written, the
orchestrator copies this whole file to `handoffs/<id>.md` for every task of the old queue.

## Queue

### Task 20261226-12
id: 20261226-12
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format name to register: `mask_tree_nibbles`. Job: `bs1_bench --format mask_tree_nibbles --sb 32,64,128`, then the timing replay at 64/1.

1. Question: how small and how fast is an index whose positions, at both levels, are one tree of bit masks, with no superblock
   numbers, no document counts and no lists of positions?
2. Hypothesis and mechanism. A mask byte says which of 8 children are occupied, and only occupied children are stored. The number of set
   bits gives every count, so counts are free. At 64/1 a superblock costs 1 root byte plus 1 byte per occupied run of 8 documents.
   `sb_containers` pays 1 count byte plus min(k, 8) bytes for k documents. The tree is never larger there, because k documents occupy at most
   min(k, 8) runs, and it is smaller whenever two documents share a run, which BP order makes common.
   The number of occupied 8-document runs is known: 769,455,187 (NOTES.md, nonzeros of the 8-document grid, same data).
3. Prediction.
   - Root and leaf masks at 64/1: 347,872,002 + 769,455,187 = 1,117,327,189 B (arithmetic from measured counts, should match to the byte),
     against 1,323.6 MB for containers plus counts today: -206 MB.
   - The superblock tree, chunk entries and the 2-byte field: about 221 MB against 283 MB today (ESTIMATED by extrapolating how occupancy falls
     as blocks grow; the weakest part of the prediction).
   - Total 64/1: 2.82 GB (range 2.77 to 2.88), 0.075 x dense SIMDBP, -8.7 % vs `sb_containers_nibbles_implied` (3,085,265,915 B).
     32/1: 2.86 GB (2.79 to 2.94). 128/1: 2.88 GB (2.84 to 2.94); there the root is 2 bytes and the document masks save nothing (+7 MB).
   - Replay 64/1: A median 500 us = 1.18 x dense SIMDBP (range 410 to 680), C 255 us = 0.98 x (215 to 340). Entering a chunk is the risk:
     counts must be computed from masks, for up to 512 superblocks. ESTIMATED, not derived from a measurement of this layout.
4. What changes and what stays fixed. New: the position structure of both levels. Fixed: maxima are plain bytes; values are coded exactly as in
   `sb_containers_nibbles_implied` (low 4 bits at a fixed place, high bits at the width of the maximum's high half, no value stored for a
   superblock with one document). So the byte difference to that format is positions and metadata only. Layout, little-endian, an empty
   term is 0 bytes at both levels:
   - A chunk is 512 consecutive superblocks (8 x 8 x 8). Only occupied chunks are stored.
   - `superblocks`: u16 number of chunks; per chunk an 11-byte entry: u16 chunk number, u8 top mask (which of its 8 groups of 64 superblocks are
     occupied), u32 offset of its body in `superblocks`, u32 offset of its body in `blocks`. Body: one mask byte per occupied
     group of 64 (which of its 8 groups of 8 are occupied), then one mask byte per occupied group of 8 (which superblocks are
     occupied), then the n maxima. n is the number of set bits in the last masks and is not stored.
   - `blocks`, one body per chunk: u16 length in bytes of the low halves; then n root masks (S/8 bits each: which runs of 8 documents are
     occupied; 4 bits at S=32, packed two per byte and padded per chunk; 1 byte at S=64; 2 bytes at S=128); then one leaf mask byte per
     occupied run, in document order; then the low halves; then the stream of high halves.
   Allowed: moving fields if a reader needs it, as long as every byte is counted and the report says what moved. No extra sampled counts in
   this task: if entering a chunk is slow, report it, and a later task can price them.
   How the two reads work:
   - All superblock maxima: walk the entries, expand the three mask levels to superblock numbers (a 256-entry table or BMI2), pair them with
     the maxima. Never touches `blocks`.
   - One superblock: binary search the entry, test the three masks, rank = set bits before it. In `blocks`, the first leaf of the superblock
     is the sum of set bits of the earlier roots. The value position needs the document counts of the earlier superblocks of the chunk (set bits of
     their leaves, skipping those with one document) and, for the high halves, count x width. Compute these prefix sums once when a chunk
     is entered and keep them in the cursor, as the `sb_containers_nibbles_implied` reader does with its counts. Expanding root and leaves into a
     64-bit bitmap (byte shuffle or BMI2) lets that reader's value code be reused.
   Write an AVX2/BMI2 path and a scalar fallback, and test both against the full decode. If time runs short, tune chunk entry first.
5. Measurement and baseline: exact bytes and round trip on all terms at 32/1, 64/1, 128/1; replay medians and p99 at 64/1, A and C (lab replay,
   kept terms only). Compare with dense SIMDBP (37.488 GB; 425.3 / 260.3 us), with `sb_containers_nibbles_implied` (3,344,233,318 / 3,085,265,915 /
   2,903,358,809 B; 397.27 / 210.54 us) and, for size only, `bic_pfor32_sbp_res_dir` (2,863,819,563 B at 64/1). Unit tests must include: one document in a
   term; one per superblock; full runs; a full chunk of 512 superblocks at S=128; chunk borders; maxima below 16 and of 255. Report the
   bytes of root and leaf masks if a test or cheap arithmetic gives them, labelled as such.
6. Criteria. Success: round trip, below 3.024 GB at 64/1 (2 % under the best that fits) and at most 1.10 x at A and C. Partial: below 3.024 GB but slower
   than 1.10 x; then the report says how the time splits into maxima and superblock reads. Failure: 64/1 at or above 3.085 GB, which would mean
   the tree's upper levels cost far more than estimated. Stop: a failing round trip that is not fixed within the task, or the hard limit.
7. Run time: 10 minutes expected for the job (size about 2 to 4, replay 1 to 3), hard limit 30.

### Task 20261226-13
id: 20261226-13
expected_minutes: 12
hard_limit_minutes: 36
geometry: 32/1,64/1,128/1

Format name to register: `min_nibbles_pfor`. Job: `bs1_bench --format min_nibbles_pfor --sb 32,64,128`, then the timing replay at 64/1.

1. Question: does choosing the smaller of two searchable layouts for each term save space, or is one of them better for nearly every term?
2. Hypothesis and mechanism. The candidates are `sb_containers_nibbles_implied` (positions in lists or bitmaps per superblock) and `pfor128_skip`
   (patched blocks of 128 postings with skip entries). They code positions differently: containers pay about 2 bytes for a lone document, while
   packed gaps adapt to the distance between documents; in crowded lists a bitmap should win. So the winner may change with list density. The earlier
   choice row (`per_term_min`, 20261216-04) saved under 0.02 %, but there one candidate was the smallest nearly everywhere, and that winner was
   not searchable. Here the totals are 5 % apart at 64/1 and both can serve both reads.
3. Prediction. 64/1: 3.00 GB (range 2.90 to 3.08), 0.080 x dense SIMDBP, about -3 % vs `sb_containers_nibbles_implied`. 32/1: 3.23 GB (3.10 to
   3.34). 128/1: 2.84 GB (2.75 to 2.90). The split between terms is unknown, so these are guesses inside one hard bound: the total cannot
   exceed the smaller candidate by more than the tags (28,638 B). Replay 64/1: A median 520 us = 1.22 x dense SIMDBP (range 400 to 780), C 250 us =
   0.96 x (212 to 330): the more query traffic goes to `pfor128_skip` terms, the closer it gets to that row's 787 / 330 us.
4. What changes and what stays fixed. Each nonempty term is encoded with both formats at the given S, and the one with fewer total bytes (blocks plus
   superblocks) is stored unchanged. A tie goes to `sb_containers_nibbles_implied`. One tag byte per nonempty term, at the start of `superblocks` and
   counted there, says which. An empty term stays 0 bytes. Both inner formats and their bytes are unchanged; the choice ignores query traffic and
   list length. Follow `mix1_t56_sbc` for the tag, for the inner offsets behind the tag, and for the reader.
   How the two reads work: read the tag, then hand the rest of the term's bytes to the existing reader of that format.
   - All superblock maxima: from the superblock level alone, with either inner reader.
   - One superblock: through the inner format's own counted directory, without decoding the term from its start.
   Call the existing readers; do not copy or retune them. The frozen reader files stay as they are; if something in them is private, copy only what is
   needed into the new reader file and say so in the report.
5. Measurement and baseline: exact bytes and round trip on all terms at 32/1, 64/1, 128/1; replay medians and p99 at 64/1, A and C (lab replay, kept
   terms only). Compare with dense SIMDBP (37.488 GB; 425.3 / 260.3 us), `sb_containers_nibbles_implied` (3,344,233,318 / 3,085,265,915 / 2,903,358,809 B;
   397.27 / 210.54 us) and `pfor128_skip` (3,530,650,162 / 3,248,837,563 / 3,045,227,294 B; 786.97 / 330.05 us). Unit tests: a list where each side wins, a tie,
   an empty term, and both readers on both sides. For the test lists, give in the report the length and density at which the winner
   changes, labelled synthetic. Do not change the bench to count tags.
6. Criteria. Success: round trip, at least 2 % (61.7 MB) under `sb_containers_nibbles_implied` at 64/1, and at most 1.10 x at A and C. Partial: the
   2 % is reached but the time is not; the next step would then be to limit the choice to rarely queried terms. Negative result: under 2 %, which means
   one layout is right for nearly all bytes and choosing per term is closed for this pair. Stop: a total above the smaller candidate plus 28,638 B at
   any geometry is a bug, fix it before reporting; otherwise the hard limit.
7. Run time: 12 minutes expected for the job (every term is encoded twice), hard limit 36.

## Reports

## Decisions
