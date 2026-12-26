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

