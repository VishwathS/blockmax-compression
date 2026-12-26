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

