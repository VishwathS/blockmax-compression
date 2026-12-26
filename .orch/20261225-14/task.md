id: 20261225-14
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1
Format name to register: `mix5_t56_sbc` (job: `bs1_bench --format mix5_t56_sbc --sb 32,64,128`).

1. Question: if the busiest 5 % of terms (1,432) use the fast layout `t56_fdir` instead of the busiest 1 % (287), does the mix fit the
   time target, and at what size?
2. Hypothesis and mechanism: queries reuse a few terms. The busiest 1 % cover 34.0 / 29.5 % of term occurrences (held-in / held-out
   queries) and the busiest 5 % cover 69.7 / 65.1 % (checkpoints/L2.md). The 1 % mix closed about 37 % (A) and 41 % (C) of the time gap between
   its parents, close to its share of occurrences, so the 5 % mix should close roughly 70 to 75 %. Each term moved to `t56_fdir` pays about
   110 KB of fixed directory at 64/1, however short it is.
3. Prediction: 64/1 about 3.86 GB (3.75 to 3.97): 3.456 GB + 157 MB of directory (arithmetic, 1,432 terms) + about 250 MB of costlier groups
   (a guess; the 1 % mix had about 75 MB). Time: A about 416 us = 0.98 x SIMDBP (380 to 470), C about 245 us = 0.94 x (225 to 285).
4. What changes against `mix1_t56_sbc`: only the cut-off, `TOP_5` instead of `TOP_1`. Fixed: both layouts, the tag byte at the end of
   `superblocks`, and the held-in query ranking (`lab::query_traffic::rank`, called by the encoder only). Reuse the public `Side` and
   `encode_as` from `mix1_t56_sbc.rs`. The new reader file may delegate to that mix's readers, since they follow only the stored tag;
   do not change the behaviour of `mix1_t56_sbc`.
   How the reads find their bytes: the last byte of `superblocks` names the side, then both reads run as in that parent. In `t56_fdir`: a fixed
   100-byte record, then one group. In `sb_containers`: a chunk entry, the counts, then one container.
   Unit tests: synthetic lists are never busy terms, so test the `t56_fdir` side by calling `encode_as` directly, and test both readers on
   both sides under the new name.
5. Measurement: bytes per level at all three geometries and the round trip; replay medians and p99 at 64/1, A and C, both parts. Compare
   with SIMDBP, then `t56sb_containers` (3.652 GB, 465 / 245 us), `mix1_t56_sbc` (3.562 GB, 549 / 349 us) and `t56_bitmap` (4.529 GB, 357 / 195 us).
   The replay uses all dev queries, held-in ones included, so the time is slightly favourable: say so in the report.
6. Success: below 1.04 x at A and C with a total under 4.0 GB, which makes it the smallest layout that fits clearly (today `t56_bitmap`,
   4.529 GB). Failure: above 1.16 x at A, or larger than `t56sb_containers` without being faster at A by more than 6 %. Either way it gives the
   second point on the size and time curve. Stop: a total at 64/1 below 3,561,756,052 B (the 1 % mix) would be unexpected; check the tag choice first.
7. Run time: the 1 % mix took 137 s for three geometries, plus 1 to 3 minutes of replay; plan 10, hard limit 30.

