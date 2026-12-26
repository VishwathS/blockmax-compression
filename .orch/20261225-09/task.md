id: 20261225-09
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format name to register: `mix1_t56_sbc` (program.md queue item 1, first of its six mixes).

1. Question: if only the busiest 1 % of terms (287) use the fast layout `t56_fdir` and all others use the small layout
   `sb_containers`, how much replay time do we win back, and for how many bytes?
2. Hypothesis and mechanism: queries repeat a few terms. These 287 terms are about 30 % of the term occurrences in
   held-out queries and 34 % in held-in ones (checkpoints/L2.md, before low-weight query terms are dropped), so a tiny
   part of the index carries about a third of the reads. The fast layout's cost is mostly its fixed directory, about
   110 KB per term, and we pay it for 287 terms instead of 28,638.
3. Prediction at 64/1. Size: 3.52 GB (range 3.49 to 3.56), which is sb_containers (3,455,593,380 B) plus about 32 MB of
   directory (287 x 110 KB) plus about 30 MB of extra group data (rough: it assumes 115 M postings in these terms), plus
   at most 28,638 tag bytes. Time: A median 555 us (520 to 600), 1.31 x dense SIMDBP; C median 365 us (335 to 400), 1.40 x.
   Arithmetic for A: 695 - 0.35 x (695 - 307) = 559. So we expect to MISS the 1.10 x target; the point of the task is
   the slope (us won per MB paid), which says whether the 5 % and 20 % mixes can reach it.
4. What changes: only which layout a term uses. The bytes of each side are exactly those of the existing formats.
   - Encoder: `codecs::lab::query_traffic::rank(postings).is_some_and(|r| r < TOP_1)` chooses `T56Fdir.encode`, otherwise
     `SbContainers.encode`. Only the encoder may call `rank`.
   - Tag: ONE byte appended at the END of `superblocks` (0 = containers, 1 = t56_fdir), counted. At the end, not the
     front, because the t56 reader needs its 16-bit words at even addresses and every stored offset counts from the front.
     An empty term stores 0 bytes at both levels and means containers.
   - Fixed: both inner layouts, thresholds, all frozen files, the traffic table.
   How each read finds its bytes: the reader looks at the tag (last byte of the superblock level; in `Stored` that is just
   before the `PAD` zero bytes), then calls the existing reader of that side.
   - All maxima: t56 side walks its directory records and unpacks each group; container side walks its chunk entries.
     Both use the superblock level only.
   - One superblock: t56 side goes straight to record group/32 and decodes one group; container side finds the chunk by
     binary search, sums its counts, then reads one container and its values.
   Reader advice: reuse the two existing `Reader` types through their `Layout` and `Timed` traits; do not copy or edit
   them. Keep both inner states, reset both in `reset`, and choose the side from the term's bytes, never from `rank`.
   Tests the coder must add: the frozen tests' synthetic lists are never busy terms, so they only exercise the container
   side. Split the encoder into an inner function that takes the choice as an argument, and test the t56 side with it:
   round trip of both levels, and both readers (counting and timed, equal tallies, equal scores) at sb 32, 64 and 128,
   including an empty list, one posting in the last document, and a fully dense list. Also one replay that mixes a
   t56 term and a container term in the same query, run twice from used states.
5. Measurement and baseline: total bytes and round trip at 32/1, 64/1, 128/1 from `bs1_bench --format mix1_t56_sbc --sb 32,64,128`;
   replay medians at 64/1, A and C, from the timing step. Compare with dense SIMDBP (37.488 GB, 425 / 260 us), `t56_fdir`
   (6.939 GB, 307 / 175 us) and `sb_containers` (3.456 GB, 695 / 468 us). Say in the report that the replay uses all dev
   queries, including the held-in half that chose the busy terms, so the time is slightly favourable.
6. Success: at least 25 % of the time gap between the two parents closed (A at most 598 us) for at most 5 % of their size
   gap (at most 3.63 GB). Failure: A above 640 us, which would mean the busy terms are not where the replay time goes.
   Stop: a round trip error, or a size outside 3.46 to 3.70 GB (check that the tag choice works and the table matches: a
   size equal to sb_containers plus about 28 KB means no term was recognised as busy). Do not tune anything.
7. Run time: 10 minutes expected, hard limit 30.

