id: 20261226-13
expected_minutes: 12
hard_limit_minutes: 36
geometry: 32/1,64/1,128/1

Format name to register: `min_nibbles_pfor`. Job: `bs1_bench --format min_nibbles_pfor --sb 32,64,128`, then the timing replay at 64/1.

1. Question: does choosing the smaller of two searchable layouts for each term save space, or is one of them better for nearly every term?
2. Hypothesis and mechanism. The candidates are `sb_containers_nibbles_implied` (positions in lists or bitmaps per superblock) and `pfor128_skip`
   (patched blocks of 128 postings with skip entries). They code positions differently: containers pay about 2 bytes for a lone document, while
   packed gaps adapt to the distance between documents; in crowded lists a bitmap should win. So the winner may change with list density. The earlier
   choice row (`per_term_min`, 20261216-04) saved under 0.02 %, but there one candidate was the smallest nearly everywhere, and that winner was
   not searchable. Here the totals are 5 % apart at 64/1 and both can serve both reads.
3. Prediction. 64/1: 3.00 GB (range 2.90 to 3.08), 0.080 x dense SIMDBP, about -3 % vs `sb_containers_nibbles_implied`. 32/1: 3.23 GB (3.10 to
   3.34). 128/1: 2.84 GB (2.75 to 2.90). The split between terms is unknown, so these are guesses inside one hard bound: the total cannot
   exceed the smaller candidate by more than the tags (28,638 B). Replay 64/1: A median 520 us = 1.22 x dense SIMDBP (range 400 to 780), C 250 us =
   0.96 x (212 to 330): the more query traffic goes to `pfor128_skip` terms, the closer it gets to that row's 787 / 330 us.
4. What changes and what stays fixed. Each nonempty term is encoded with both formats at the given S, and the one with fewer total bytes (blocks plus
   superblocks) is stored unchanged. A tie goes to `sb_containers_nibbles_implied`. One tag byte per nonempty term, at the start of `superblocks` and
   counted there, says which. An empty term stays 0 bytes. Both inner formats and their bytes are unchanged; the choice ignores query traffic and
   list length. Follow `mix1_t56_sbc` for the tag, for the inner offsets behind the tag, and for the reader.
   How the two reads work: read the tag, then hand the rest of the term's bytes to the existing reader of that format.
   - All superblock maxima: from the superblock level alone, with either inner reader.
   - One superblock: through the inner format's own counted directory, without decoding the term from its start.
   Call the existing readers; do not copy or retune them. The frozen reader files stay as they are; if something in them is private, copy only what is
   needed into the new reader file and say so in the report.
5. Measurement and baseline: exact bytes and round trip on all terms at 32/1, 64/1, 128/1; replay medians and p99 at 64/1, A and C (lab replay, kept
   terms only). Compare with dense SIMDBP (37.488 GB; 425.3 / 260.3 us), `sb_containers_nibbles_implied` (3,344,233,318 / 3,085,265,915 / 2,903,358,809 B;
   397.27 / 210.54 us) and `pfor128_skip` (3,530,650,162 / 3,248,837,563 / 3,045,227,294 B; 786.97 / 330.05 us). Unit tests: a list where each side wins, a tie,
   an empty term, and both readers on both sides. For the test lists, give in the report the length and density at which the winner
   changes, labelled synthetic. Do not change the bench to count tags.
6. Criteria. Success: round trip, at least 2 % (61.7 MB) under `sb_containers_nibbles_implied` at 64/1, and at most 1.10 x at A and C. Partial: the
   2 % is reached but the time is not; the next step would then be to limit the choice to rarely queried terms. Negative result: under 2 %, which means
   one layout is right for nearly all bytes and choosing per term is closed for this pair. Stop: a total above the smaller candidate plus 28,638 B at
   any geometry is a bug, fix it before reporting; otherwise the hard limit.
7. Run time: 12 minutes expected for the job (every term is encoded twice), hard limit 36.

