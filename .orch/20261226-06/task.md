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

