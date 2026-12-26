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

