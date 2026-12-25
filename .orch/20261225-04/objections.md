OBJECTIONS 20261225-04
1. claim: This is the new smallest layout that does both reads, beating sb_containers by 834.1 / 591.8 / 417.8 MB.
   objection: The byte differences are right, but the two layouts do not offer equivalent reads. sb_containers keeps raw values and maxima and fetches a superblock without decoding postings. This format needs a binary search, a recursive BIC decode of up to two 128-posting frames, value chunks with patch loops, and residual restoration against the maximum. Reading all maxima is also a recursive BIC decode of the term's whole superblock list (about 462 / 348 / 255 million entries over all terms, estimated) plus unpacking the maxima. decode_proxy_ns is NA. Most of the gap comes from the coding inherited from the baseline (BIC positions, patched residuals), not from the change tested here.
   would settle it: A read-cost proxy for both operations on the same query terms for both formats. Until then, call it "smallest bytes with a path for both reads, cost unmeasured, provisional", and do not call the 418-834 MB a like-for-like gain.
   severity: high
2. claim: The format allows fetching one superblock and reading all maxima (both abilities, verified).
   objection: Only half is checked on real data. The bench calls decode_blocks and decode_superblocks on all terms, but never read_superblock. The new format has no single-superblock reader of its own. The unit test copies the old bytes into a fresh Vec and calls the baseline's read_superblock, on synthetic lists only (bic_pfor32_sbp_res_dir.rs tests). The baseline's reader was also only tested synthetically (open question 20b). decode_blocks does not use the new superblock list at all.
   would settle it: A read_superblock for this layout (skipping the u32 length, no copy), compared with the full decode for every superblock of real terms, including the longest lists and those with m > 256.
   severity: medium
3. claim: Superblock maxima can now be read without the document level, so the dependency search cares about is removed.
   objection: The data dependency is removed (decode_superblocks uses enc.superblocks only; the unit test passes with empty blocks). Nothing shows the read is now cheap enough. The list has no directory and is decoded recursively from the start. The element count falls only from postings to occupied superblocks, about 31 / 23 / 17 % of 1.50 billion (estimated). Dense SIMDBP, the reference quoted as 13 times larger, finds one maximum with a header read and one group unpack.
   would settle it: Decode time of all maxima on real query terms: this format against the baseline (positions-derived) and dense simdbp.
   severity: medium
4. claim: BIC stores the superblock numbers 16-17 % smaller than Elias-Fano, as predicted because occupied superblocks come in runs.
   objection: The comparator is the lab's simplified partitioned EF (cuts every 32 elements, plain 13-byte partition headers), measured as the pef_vpack32 minus pef_vpack32_sbd difference (241.9 / 163.9 / 107.3 MB). It is not Elias-Fano in general or optimised PEF. Some of the 38.8 / 26.6 / 18.0 MB saving may be header overhead. The run mechanism was not measured (no run lengths or zero-bit share). The bits per occupied superblock (3.5 / 3.2 / 2.8) divide measured bytes by estimated counts.
   would settle it: Word it as "smaller than our lab PEF". Count occupied superblocks and BIC header bytes against payload bytes. Compare with an optimally partitioned EF if the claim is meant to be about the codec.
   severity: low
5. claim: Totals are smaller than pef by 377.7 / 288.4 / 220.5 MB.
   objection: The subtraction is right, but pef has raw 8-bit values and no counted directory, while this row has patched residuals and a directory. The difference mixes value coding, position coding and an extra ability, and says nothing about the change in this task. The single-change comparison is against bic_pfor32_sbd_res_dir: +203.1 / +137.3 / +89.3 MB, which is 7.3 / 5.0 / 3.3 % larger.
   would settle it: Lead with the +203 / +137 / +89 MB price and label the pef line as a whole-stack comparison.
   severity: low
6. claim: The measured total is the price of having both reads in this stack.
   objection: It is an upper bound for this design, not the price. The count m is now stored twice per term (the trailing m in the old bytes and the u32 count written by write_positions), on top of the new u32 length. The report mentions only one u32; the extra is about 0.11 MB. The naive 16-byte directory entries are kept, including the 46,963,056 B rank field. A reader that has already decoded the superblock list knows each rank, so that field may be unnecessary for the search path. The task forbade removing it.
   would settle it: State "upper bound, directory untuned". Test a variant without the rank field and the duplicate count in a later task.
   severity: low
7. claim: The result holds at block size 1 as a general price of storing superblock positions.
   objection: It is measured only on bp_spladev3 in BP order. Both the BIC position stream and the new superblock list benefit from runs that BP ordering creates. The shuffled order was not tried.
   would settle it: The same two rows (baseline and sbp) on the shuffled order, or keep "BP order only" on the claim.
   severity: low

Checks that found no fault: the job ended with rc 0, all three results.tsv rows are "yes", blocks= equals the baseline to the byte, the new length prefix and count are inside the counted bytes, and the totals are within 4 MB of the written prediction. The term dictionary is excluded here as in the other rows.
