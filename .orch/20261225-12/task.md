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

