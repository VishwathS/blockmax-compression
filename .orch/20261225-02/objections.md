OBJECTIONS 20261225-02
1. claim: Saving more than 52 MB shows packed chunks are a weak baseline for values, and earlier value gains should be described that way (Report 02).
   objection: The 66.2 MB is measured only against patched packing of plain values. The packed residual format (bic_pfor32_sbd_res) already beats this Huffman row by 86.8 MB at 32/1 and 15.4 MB at 64/1 (2,568,711,311 vs 2,655,538,094; 2,533,138,152 vs 2,548,526,943). So the sweeping wording does not apply to the residual gains. 66 MB is also about 5 % of an estimated 1.33 GB of value bytes. The 52 MB line was 2 % of the total, not a measure of how weak a value coder is.
   would settle it: Limit the statement to "plain-value patched chunks sit at least 0.35 bits above per-term order-0 coding". Test Huffman on residuals before judging the residual rows.
   severity: high
2. claim: 2,460,395,893 B at 128/1 is below the bare best (results.tsv row, "yardstick").
   objection: It is below only at 128/1, by 40.2 MB, and loses at 32/1 and 64/1. A value cannot be reached without decoding the term's codes from the start, and no directory or restart points are counted. It must not enter the current-best table. The "bare best" has no directory either, but its chunks can be skipped by their headers; the counted-directory version of it is a different group.
   would settle it: Keep the row labelled "reference, not a layout". A version with restart offsets counted would be needed to compare.
   severity: medium
3. claim: This is the entropy reference for value coders.
   objection: It is one upper bound for per-term order-0 coding (code tables and whole-bit loss included). It is not a floor for residual, context or per-superblock coders, and the residual rows already go below it. Older notes (MORNING_REPORT.md, question 18 text) call the planned item a "lower-bound reference", which would be wrong.
   would settle it: Per-term empirical entropy computed directly, plus the wording "order-0 Huffman, plain values".
   severity: medium
4. claim: The result broadly matches the prediction (inside the 2,127 to 2,240 MB range).
   objection: The saving was 66 MB against about 96 predicted, 31 % short. The implied value cost is about 6.76 bits (7.11 estimated minus 0.353), against a guess of 6.6 and a hand-calculated all-term entropy of 6.83. That suggests per-term distributions differ much less from the global one than assumed. This is an inference, since neither per-term entropy nor table bytes were measured.
   would settle it: Record the miss with that assumption named as untested; a per-term entropy count on study.tsv or a sample.
   severity: low
5. claim: The method (credit).
   objection: This is standard canonical Huffman with package-merge length limiting (Huffman 1952; Larmore and Hirschberg 1990). Neither the report nor the code cites a source for the length limit, and none of it is ours.
   would settle it: A citation in the catalogue entry.
   severity: low

