id: 20261226-08
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format name to register: `t56_bitmap_sizes` (`bs1_bench --format t56_bitmap_sizes --sb 32,64,128`).

1. Question: can Parker's dense/sparse groups drop the 2-byte offset of every occupied group, at no real cost in time?
2. Hypothesis and mechanism: in `t56_bitmap` each occupied group has a 1-byte kind and a 2-byte offset. The kind already gives
   the group's exact byte length: kind 1 to 8 is a packed width, so 32 x kind bytes; kind above 8 is kind - 8 pairs, so
   2 x (kind - 8) bytes. The offset is therefore the sum of at most 31 earlier lengths, counted from the 4-byte base stored
   every 32 groups. Those 32 kind bytes fit one AVX2 register, so the sum takes a few instructions.
3. Prediction (written before the run). Size at 64/1: 4.15 GB (range 4.13 to 4.18) = 0.111 x dense SIMDBP, about 380 MB (8.4 %)
   less than `t56_bitmap`. 32/1 about 4.42 GB, 128/1 about 3.93 GB. Arithmetic: about 180 million occupied document groups
   (ESTIMATED: the model's 3.08 GB payload taken from the measured 3.775 GB, then the per-term headers and bitmaps, then 3.125
   bytes per group) x 2 = 361 MB at every S, plus 10 to 30 MB at the superblock level. Replay at 64/1: A median 372 us (range 350 to 410) = 0.88 x dense
   SIMDBP, C 203 us (range 190 to 225) = 0.78 x.
4. What changes, relative to `t56_bitmap`: only the `offsets` section is gone, at both levels. Unchanged: the 16-byte header, the
   bitmap, the rank count per 8 words, the 4-byte base per 32 occupied groups (in 2-byte words), the kind bytes, the group bytes
   (`encode_group`, `decode_group`), and the 32 zero bytes at the end, which also make a 32-byte load of kinds safe. Leave
   `t56_bitmap.rs` itself alone, apart from making a helper visible if needed; say so in the report.
   How the two reads find their bytes:
   - All superblock maxima: from the superblock level alone. Walk the set bits of the bitmap in order and keep a running payload
     position, adding each group's length from its kind. No rank, base or sum is needed.
   - One superblock: bitmap bit, then rank, as in `t56_bitmap`. Payload position = base[rank / 32] + the sum of the lengths of the
     kinds from 32 x (rank / 32) up to rank - 1. Then decode that one group; the cursor keeps the last group, as today.
   - Timed reader: load the 32 kinds of the chunk, turn each into its length in 2-byte words (kind - 8 for pairs, 16 x kind for
     packed; at most 128, so it fits an unsigned byte), clear the entries at rank % 32 and later with a mask, and add up with
     `_mm256_sad_epu8`. Keep a scalar fallback behind the usual feature check, and test that both give the same sums.
   Unit tests: empty list; one group; 31, 32, 33, 64 and 65 occupied groups; chunks of only 8-bit packed groups (largest sum,
   31 x 128 words); mixed kinds; the row is exactly 2 bytes per occupied group shorter than `t56_bitmap`'s for the same list;
   every superblock read compared with the full decode.
5. Measurement: bytes and round trip on all terms at 32, 64, 128; replay median and p99 at 64/1, A and C. Baselines: dense SIMDBP
   (37.488 GB, 425 / 260 us) first; then `t56_bitmap` (4.529 GB, 357 / 195 us, another build, so differences under about 6 % are
   not a finding) and `sb_containers_nibbles_implied` (3.085 GB, 397 / 211 us).
6. Success: round trip on all terms, at least 300 MB below `t56_bitmap` at 64/1, and at most 1.10 x dense SIMDBP at A and C. Failure:
   saving under 200 MB (then the group count estimate is wrong, say so), or A above 1.10 x. It cannot become the smallest
   layout; it measures what a cheaper directory is worth in Parker's own group format. Stop: one round only.
7. Run time: about 10 minutes (bench 2 to 4, replay 1 to 3); hard limit 30.

