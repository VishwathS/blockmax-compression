OBJECTIONS 20261226-08
1. claim: t56_bitmap_sizes is a success: 383 MB smaller than t56_bitmap and fits the time target (345.44 / 182.81 us).
   objection: It is beaten on size, and not faster, against a layout already measured. sb_containers_simd is 3.456 GB at 325.52 / 180.51 us, so this row (4.146 GB, 345 / 183) is 690 MB larger and no faster (separate builds). It is also 1.06 GB larger than nibbles_implied (3.085 GB), though faster than that one. The report names only the latter's size.
   would settle it: Say next to the result that it is not on the size/time frontier. It only prices a change to our t56_bitmap.
   severity: high
2. claim: Most of the gap to t56_bitmap is in the maxima pass; the layout is perhaps slightly faster.
   objection: The two maxima readers differ in effort. `t56_bitmap.rs` calls `find(b, &sections, rank)` for every group even though it walks all groups in order, while the new reader keeps a running position that t56_bitmap could use too. So 95.02 to 83.95 us (A) and 94.62 to 83.61 us (C) is probably a reader change, not a benefit of removing offsets. Superblock reads are flat (262.27 to 261.14 at A, 100.25 to 98.35 at C).
   would settle it: Give t56_bitmap the running-position maxima loop and time both from one binary.
   severity: medium
3. claim: The offsets can be dropped at no real cost in time.
   objection: The comparison is across builds (20261225-11 against tonight), with about 6 % drift. A cost or gain of a few percent from `sum_words` on each group read cannot be seen. The result holds only with AVX2; the scalar fallback is untimed.
   would settle it: A same-session, same-binary A/B of t56_bitmap and t56_bitmap_sizes with several runs. Until then write "no difference larger than about 6 %".
   severity: medium
4. claim: This measures what a cheaper directory is worth in Parker's own group format.
   objection: Only the group encoding follows Parker's hybrid, and it is our reconstruction with our 56 threshold. The bitmap, rank, base and offset directory is ours. Parker's fused directory, as we rebuilt it, is t56_fdir (6.939 GB), and it does not have this 2-byte offset array. Deriving offsets from lengths is an ordinary sampled-offset trick, and notebook question 5g had already listed it as redundancy.
   would settle it: Word it as "our compact-bitmap variant of the T56 groups; known technique", with no statement about Parker's layout.
   severity: medium

