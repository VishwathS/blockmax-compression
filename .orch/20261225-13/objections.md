OBJECTIONS 20261225-13
1. claim: Packing values costs about +15 % on one-superblock reads, or about 22 us per 100 MB saved.
   objection: This measures one new scalar reader, not the price of packing. It has a different chunk load (a 256-entry run array) and unpacks one value at a time with a refill branch; pdep and SIMD are unused. Task 12 the same night showed that reader code alone moves this part from about 372 to 238 us.
   would settle it: A packed reader tuned to the same level as sb_containers_simd, timed beside it.
   severity: high
2. claim: Verdict "in between": 429 us is over the 410 us limit, +15 % against 372 us.
   objection: 372 us comes from an older build, and sb_containers has no timing.tsv row. 429 is only 4.6 % over the limit, inside the roughly 6 % build noise the queue states. The unchanged maxima pass reading 316 vs 323 us suggests the build offset is small, but the baseline was never re-timed. The verdict and the us-per-MB price are provisional.
   would settle it: Time sb_containers and sb_containers_packed in the same session.
   severity: medium
3. claim: 3.191 GB, a smaller sb_containers.
   objection: The relevant comparison is now sb_containers_simd: packed is 264 MB smaller but 2.3x slower at A (748 vs 326 us) and 2.7x at C (491 vs 181 us). Most of that is the untuned maxima pass, kept on purpose. The size saving must not be quoted with the simd row's time, and no layout with both exists.
   would settle it: Build and time the combination.
   severity: medium
4. claim: About 1.2 % larger than pef, 18 % faster at A and 12 % at C.
   objection: The pef times (915 / 559 us) are stored numbers from an earlier build with an untuned reader. pef was not re-timed here. It is also not the current best in size: bare bic_pfor32_sbd_res is 2.533 GB, and bic_pfor32_sbp_res_dir, which serves both reads, is 2.864 GB.
   would settle it: Same-session timing of pef, or drop the speed percentages.
   severity: medium
5. claim: One superblock can be read with packed values and no stored width.
   objection: The document level can no longer be decoded on its own: widths come from the superblock maxima, and entering a chunk needs all its maxima and counts (up to 256 of each) to find any value run. In real search that is a dependency on the superblock level that the replay's warm, back-to-back passes may hide. Only 64/1 was timed, and the timed reader was checked on real data only for kept terms at 64/1.
   would settle it: Bytes and lines touched per fetch, and end-to-end search.
   severity: low
6. claim: The saving is explained by each superblock's maximum bounding its values (6.59 bits per value).
   objection: The 264.5 MB saving is just above the predicted range (150 to 263) and much above the point guess of 206. All-term round trips and an identical superblocks= make missing bytes unlikely. No width histogram was taken, so how much comes from one-posting or low-maximum superblocks is unknown. The max-bounded width is frame-of-reference coding tied to Parker's superblock-relative idea and should be credited so.
   would settle it: A histogram of widths weighted by postings, and the credit line.
   severity: low

