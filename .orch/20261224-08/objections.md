OBJECTIONS 20261224-08
1. claim: sb_containers is worth keeping in view: 23.7 % smaller than t56_bitmap at 64/1, with only bic_pfor32_sbd_res_dir and dense simdbp given as other references.
   objection: The report leaves out pef, the reference that also stores superblock positions separately and so can read all maxima without the block level. sb_containers is larger than pef at every geometry: 3,801.0 vs 3,344.6 MB (+456), 3,455.6 vs 3,152.2 MB (+303), and 3,199.7 vs 3,002.4 MB (+197). The success bar was set against t56_bitmap, which many rows already beat by far more. pef has no one-superblock directory, so this is a trade-off, but it has to be stated.
   would settle it: Add the pef row to the comparison and state the premium (+9.6 % at 64/1) as the price of the access.
   severity: high
2. claim: blocks= matches the prediction, and the superblock level costs 979 MB at 64/1 (the split of the two levels).
   objection: The split is not comparable with other formats. blocks cannot be decoded without superblocks: decode_blocks reads superblock numbers, counts and block offsets from enc.superblocks. The count bytes (347,872,002 B at 64/1) and the 4-byte block offsets are block-level metadata booked under superblocks=. So blocks= 2,477 MB understates the block level and must not be set against t56's 3,775 MB or pef's 2,640 MB. The total is unaffected.
   would settle it: Report a split with counts and block offsets moved to the block side, or quote totals only.
   severity: high
3. claim: All maxima of a term can be read from the superblock level alone (the convenience the task set out to price).
   objection: That level is 978.9 MB at 64/1. This is larger than t56's 753.7 MB, pef's 511.8 MB and bic_pfor32_sbd's 335.7 MB. The maxima are interleaved per chunk with block metadata, and numbers in dense chunks must be expanded from a bitmap. "Can be read independently" is not "cheap to read", and no speed was measured.
   would settle it: A read-cost proxy for all-maxima reads against pef and t56_bitmap.
   severity: medium
4. claim: One superblock can be fetched without decoding other postings, like t56_bitmap.
   objection: The two accesses are not equivalent. Here a fetch binary-searches the chunk entries, expands the chunk's numbers and sums up to 256 count bytes, a linear scan. t56 uses a rank bitmap and an offset. read_superblock was checked only on synthetic lists, since bs1_bench's check_roundtrip calls only decode_blocks and decode_superblocks (src/bs1/mod.rs:79-93).
   would settle it: read_superblock checked against the full decode on real terms, including the longest, plus a count of bytes touched per fetch.
   severity: medium
5. claim: Array-or-bitmap containers have now had their test at block size 1.
   objection: Values, maxima and counts are all raw bytes by design, so the total measures mostly the missing value compression and the stored metadata, not the container idea. The position part alone (975.8 MB at 64/1) is close to BIC's 945.2 MB (estimated by subtraction), and it rests on separately booked numbers and counts, so that comparison is not like for like either. The row is neither a ranking of the family nor a lower bound for it.
   would settle it: A component split (positions, values, maxima, counts, numbers and entries) set beside the same components of pef.
   severity: low
