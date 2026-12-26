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

