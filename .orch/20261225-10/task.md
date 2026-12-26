id: 20261225-10
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format name to register: `t56sb_containers` (program.md queue item 2).

1. Question: if the superblock maxima use the fast T56 layout and the documents stay in containers, does the layout come
   near the time of dense SIMDBP while staying under 4 GB?
2. Hypothesis and mechanism: about 60 % of the time gap between `sb_containers` and `t56_fdir` is reading all superblock
   maxima (323 us against 87 us at 64/1 A, checkpoints/SIM2.md). Containers scatter each maximum to its place one by one;
   T56 finds each group of 256 directly and unpacks dense groups with SIMD. The document reads keep their cost.
3. Prediction at 64/1. Size: 3,652.6 MB (3.64 to 3.67 GB), +197 MB or +5.7 % over sb_containers, as this sum:
   superblock level 766.0 MB (exactly the `t56_fdir` superblock bytes, measured); documents and values 2,476.7 MB (the
   sb_containers document level); counts 347.9 MB (moved, same bytes); chunk locators 61.9 MB (540 x 4 B x 28,638 terms).
   Time: A median 480 us (445 to 540), 1.13 x dense SIMDBP; C median 250 us (230 to 290), 0.96 x.
   Arithmetic for A: 87 us for the maxima + 372 us for the documents + about 20 us because a document read now gets the
   list of occupied superblocks from a T56 group instead of from a stored bitmap.
4. What changes against `sb_containers`: the superblock level, and where the locators and counts live. Container rule
   (k position bytes if k < sb/8, otherwise a bitmap of sb/8 bytes) and one byte per value stay fixed.
   - `superblocks` = exactly `T56Fdir.encode(docs, sb, postings).superblocks`. One T56 group covers 256 superblocks, which
     is exactly one container chunk. A superblock is occupied if its maximum is nonzero, so numbers are not stored again.
   - `blocks` = a locator table, then one body per non-empty chunk. Table: one u32 per chunk of 256 superblocks, for ALL
     ceil(superblocks / 256) chunks, holding the byte offset of the chunk's body in `blocks` (0 for an empty chunk; a real
     offset is never 0, because the table comes first). Body: n count bytes (documents - 1, one per occupied superblock,
     in order), then the n containers, then all the chunk's values in document order.
   - An empty term stores 0 bytes in `blocks`; its superblock level is whatever `t56_fdir` stores.
   This is the answer to program.md's "say where they go and count them": numbers come from the maxima, offsets go to the
   locator table, counts go to the front of each chunk body. All are counted.
   How each read finds its bytes:
   - All maxima: exactly the `t56_fdir` maxima read, superblock level only.
   - Superblock j: chunk c = j / 256. Locator c gives the body (0 = nothing there). On entering a new chunk, decode T56 group
     c of the superblock level to get the 256-bit set of occupied superblocks; sum the n counts once to get the start of
     every container and value run; keep these in the state. Then j's rank in the set gives its container and values. No
     other posting is decoded, and there is no binary search.
   Reader advice: the timed state can follow `ChunkState` in the `sb_containers` reader. For a packed group, unpack to
   256 values and turn "nonzero" into bits; for a pair group, set one bit per pair. Count what is decoded the same way in
   both twins (a packed group = 256 impacts, a pair group = its positions and impacts, plus k positions and k impacts per
   container read). Check the locator before decoding the group, so an empty chunk costs one load.
   Existing helpers may be made `pub(crate)`; do not change what they do.
   Tests to add: chunks with 1, 31, 32 and 256 occupied superblocks; a pair group and a packed group at the superblock level;
   an empty chunk between two full ones; a last chunk that is not full; k = sb/8 - 1 and k = sb/8; the byte count of
   `blocks` against the formula above.
5. Measurement and baseline: total bytes and round trip at three geometries from
   `bs1_bench --format t56sb_containers --sb 32,64,128`; replay medians at 64/1, A and C. Compare with dense SIMDBP
   (37.488 GB, 425 / 260 us), `sb_containers` (3.456 GB, 695 / 468 us), `t56_fdir` (6.939 GB, 307 / 175 us) and `pef`
   (3.152 GB, 915 / 559 us).
6. Success: `vs_simdbp` at most 1.10 at both A and C, under 3.7 GB; that would be the first layout under 4 GB inside the
   target. Partial: A between 1.10 and 1.25 x (then the document read is what to speed up next). Failure: A above 1.25 x,
   meaning the occupancy step or the longer path to a container costs more than expected. Stop: a round trip error, or
   a superblock level at 64/1 that differs from 766,039,074 B. Do not compress the locators or counts in this task.
7. Run time: 10 minutes expected, hard limit 30.

