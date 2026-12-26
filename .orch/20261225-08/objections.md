OBJECTIONS 20261225-08
1. claim: The change leaves bytes and replay time unchanged, with success defined as "same bytes, `vs_simdbp` about 1.00".
   objection: Neither half of the success criterion was checked. timing.tsv has `simdbp_median_us` = NA, `vs_simdbp` = NA and `fits_within_10pct` = NA for A and C. results.tsv has only one smoke4 row (2400 B, a31994a), with nothing from before the edit to compare it to. "Job DONE, round trip yes, timing ok" therefore does not mean the task succeeded. The report admits both gaps.
   would settle it: A base-commit run on smoke4 giving block bytes 1344, superblock bytes 1056 and a time to compare. Otherwise record the criterion as "not evaluated".
   severity: medium
2. claim: The smoke4 replay times (A 0.23 us, C 0.21 us, about 0.4 ns per decoded number) are measurements of `simdbp`.
   objection: They cannot show any 10 % effect. They cover 5 queries over 4 terms. The A repeats span 0.21 to 0.26 us, about 22 % of the median. With n = 5, the "p99" is just the slowest query (`rank(0.99)` in examples/bs1_access.rs takes index ceil(0.99 x 5) = 5). Data this small should sit entirely in cache.
   would settle it: Treat these rows only as proof that the timing step runs. Any speed statement needs the full-data replay.
   severity: medium
3. claim: Full-data prediction of 37.488 GB and about 439 us at 64/1 A, 1.00 x dense SIMDBP.
   objection: Both numbers are earlier measurements (20261215-08 and checkpoints/SIM2.md), not results of this task or of commit a31994a. They must not be restated as confirmed by it. The report says they cannot be tested on smoke data.
   would settle it: A full-data job on this commit, or leaving the prediction marked "untested".
   severity: low
4. claim: results.tsv row 20261225-08: `simdbp` 64/1, 2400 B, 136.1702 bits/posting, `roundtrip_all_terms` yes.
   objection: "All terms" here means 4 terms and 141 postings (520 documents). The bits/posting figure mostly reflects padding and headers on tiny rows. The row sits in the same table as the bp_spladev3 rows and differs only in the dataset column.
   would settle it: Keep smoke4 rows out of the catalogue and current-best tables, and label them as dry-run rows.
   severity: low
