OBJECTIONS 20261226-04
1. claim: "Smaller than sb_containers_res at all three geometries, so residuals show no size gain in this comparison."
   objection: The two formats differ in more than residuals. res also stores a 4-bit width for every superblock with 2 or more documents, and implied uses a 4-bit value split with widths derived from the maximum. If roughly half of the 347.9M occupied superblocks have 2 or more documents (assumed, never counted), res spends on the order of 90-100 MB on widths, against a net gap of only 37.7 MB (blocks= 2,144,045,959 vs 2,106,374,833). Residual payload may well be smaller, with the width field hiding it. The result compares two containers and says nothing about residuals as such.
   would settle it: count the multi-document superblocks and report width bytes and payload bytes separately for res; or compare residuals and plain values under the same width rule.
   severity: medium
2. claim: 3.085 GB is the smallest layout that fits the time target.
   objection: "Smallest" holds only among layouts with a timed reader, and reader effort is very uneven. The bare best is 2.533 GB (bic_pfor32_sbd_res, 20261216-07), about 550 MB smaller, and has no tuned reader. "Fits" is shown at 64/1 only, on kept terms, in lab replay, on a CPU with AVX2 and BMI2; the scalar path is untimed. It does not carry to the 32/1 (3.344 GB) or 128/1 (2.903 GB) rows.
   would settle it: say "smallest among timed layouts, 64/1, lab replay"; time 32/1 and 128/1 before saying anything about fit there.
   severity: medium
3. claim: the replay ratios 0.934 x (A) and 0.809 x (C) against dense SIMDBP.
   objection: The 425.30 / 260.30 us baseline is a stored number from another build, not rerun in this session, and builds differ by about 6 % (NOTEBOOK). The pass survives that margin, but the exact ratio does not. The "0.3 % / 0.4 % slower than nibbles" difference (397.27 vs 396.19 us, separate runs) is noise and supports no statement either way about the cost of skipping single values.
   would settle it: dense SIMDBP, nibbles and implied timed in one session, alternating.
   severity: low
4. claim: the saving comes from one-document superblocks, as hypothesised.
   objection: The number of one-document superblocks was never counted; the prediction rested on "about half". The bytes match the direction, and the unit test recomputes length on synthetic lists, but the mechanism on real data is inferred: 115,259,166 B at 64/1 is not tied to a count.
   would settle it: count the one-document superblocks and check the saving equals the sum of (4 + high_width(max)) bits over them, within the byte-rounding.
   severity: low
5. claim: round trip yes on all terms, so the layout as timed is verified.
   objection: The all-terms round trip is the format's own decoder in bs1_bench. The new timed AVX2 reader is checked on real data only through the replay hash: 64/1, the kept query terms, and the counting pass (C=true, bs1_access.rs:647-658); the timed passes are not hashed. Synthetic unit tests cover the rest.
   would settle it: run the timed reader against the decoder over every occupied superblock of every term.
   severity: low
6. claim: dropping lone values is part of a new layout.
   objection: Not storing a value that equals an already stored maximum is ordinary implicit-value elimination, applied to Parker's superblock maximum. It should be credited that way, not presented as a new technique.
   would settle it: word the catalogue entry accordingly.
   severity: low

