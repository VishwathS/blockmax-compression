OBJECTIONS 20261226-12
1. claim: the mask tree is slower than dense SIMDBP at both A and C (1.302 x and 1.148 x), so the layout misses the time target.
   objection: C at 1.148 is inside the notebook's own borderline band (1.04 to 1.16, "builds differ by about 6 %"), so it is not a clear fail. A is a clear miss, but only for one first-attempt reader that was not profiled. It takes one scalar loop step per occupied superblock skipped (readers/mask_tree_nibbles.rs, avx2::read). The maxima pass also went from 87 to 112 us although the superblock level is smaller (570 vs 979 MB). Neither cause is measured. The report's "likely cause" covers only the document reads. The result shows this reader is slow, not that the layout is. The notebook's own rules (questions 38 and 47) do not let a layout be rejected on an untuned reader when its bytes beat the best that fits.
   would settle it: time the parts of both passes, try sampled counts with their bytes included, and time it in one binary and session with sb_containers_nibbles_implied and dense SIMDBP.
   severity: high
2. claim: -8.3 % against sb_containers_nibbles_implied at 64/1 (-13.8 % at 32/1) is what the tree saves.
   objection: the gain depends strongly on geometry. At 128/1 it is only -0.8 % (2,880,282,618 vs 2,903,358,809 B, -23 MB), which is close to a tie. The report's "1.2 % smaller than bic_pfor32_sbp_res_dir" holds at 64/1 only among 64/1 and 128/1: at 128/1 the tree is 98 MB larger than that row (2,880,282,618 vs 2,781,849,487). The saving also depends on documents sharing 8-document runs, so it is for bp_spladev3 in BP order only.
   would settle it: quote all three geometries together; measure in shuffled order or on a second dataset before generalizing.
   severity: medium
3. claim: (risk when recording) this is a new size result for a searchable layout.
   objection: it does not change "smallest that fits", which stays sb_containers_nibbles_implied. It is also not the smallest measured with access: bic_pfor32_sbd_res_dir (one-superblock access, not maxima alone) is 2,726,484,668 B, 102 MB smaller, and bare bic_pfor32_sbd_res is 295 MB smaller. It should be recorded as "smallest timed layout with both reads, does not fit (A)", and nothing stronger.
   would settle it: word the catalogue and current-best entries that way.
   severity: medium
4. claim: the tree is 1.39 x (A) and 1.42 x (C) the time of sb_containers_nibbles_implied, with +131 / +62 us from superblock reads.
   objection: the baseline times come from another run and binary (20261226-04, 00:53, load 1.77, against 05:22, load 1.86), and dense SIMDBP is the stored 425.3 / 260.3 us. The large gap is probably real, but the split into maxima and superblock increments is not precise to a few us.
   would settle it: run both layouts alternately in one session.
   severity: low
5. claim: the sizes match the prediction, with root and leaf masks of 1,117,327,189 B and upper levels of 222.4 MB.
   objection: the mask figure was never measured on this format. It is arithmetic from an 8-document grid count plus a superblock count itself derived from two other formats' sizes. The report labels it correctly. It should not be recorded as a measured split, or as confirming the "should match to the byte" prediction. Only the totals are measured.
   would settle it: a counter or example that sums root and leaf bytes on all terms.
   severity: low
6. claim: the readers are correct (answer hashes and round trip).
   objection: the all-term round trip tests the format's decoder, not the timed reader. On real data the timed reader was checked only through the replay hashes at 64/1 on kept terms. The 32-superblock and 128-superblock paths have synthetic tests only (20261226-12.readers.log). This does not affect the sizes.
   would settle it: compare the timed reader with the full decode on every occupied superblock at all three geometries.
   severity: low
7. claim: the position structure (one tree of bit masks, counts implied by set bits) is presented without a source.
   objection: hierarchical and tree-encoded bitmaps are known, for example Lang et al., "Tree-Encoded Bitmaps", SIGMOD 2020, and Pibiri's recursive universe partitioning ("Slicing", 2021). Both are cited from memory, so check them. The values are those of sb_containers_nibbles_implied unchanged. At most this is a known structure applied to two block-max levels.
   would settle it: add the citations to the catalogue row.
   severity: low

