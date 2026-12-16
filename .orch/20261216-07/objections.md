OBJECTIONS 20261216-07
1. claim: The block-level saving falls inside the predicted range, so the "gains add" hypothesis is confirmed as written.
   objection: It misses the prediction by a wide margin in the good direction. From results.tsv, blocks= went from 2,279,086,539 to 2,126,037,355 / 2,197,475,347 / 2,253,105,768. That is -153.0 / -81.6 / -26.0 MB, or -0.816 / -0.435 / -0.138 bits per value. The predicted ranges (HANDOFF Task item 3) were -0.20 to -0.60 and -0.10 to -0.40 at 32/1 and 64/1. Both are outside, so success criterion 6 ("inside the predicted range at 32/1 and 64/1") is not met. The gain is also much larger than the two gains added together. From bic_vpack32_sbd (2,326,112,422), patching alone saved 47.0 MB and residuals under max-width chunks saved 68.1 MB at 32/1, which sums to 115.1 MB. The combination saved 200.1 MB, about 85 MB more than the sum. Nobody explained why. The mechanism in the hypothesis (patching turns lone large residuals into exceptions) predicts "additive or a little better", not 2.2x the max-width residual gain. A gain this much bigger than predicted needs a mechanism, or a check that rules out an accounting artifact, before it is recorded.
   would settle it: Per-S histograms of chunk widths and exception counts for bic_pfor32_sbd against bic_pfor32_sbd_res: how many chunks are width 0 or 1, how many exceptions there are, and how many chunks hit the 15-exception cap. Also a breakdown of blocks= into position bytes, header bytes and payload bytes, showing that the position and header bytes are identical to bic_pfor32_sbd and only the payload shrank. The planner should state the prediction miss and which assumption failed.
   severity: high

2. claim: The coder's report is enough to record the finding.
   objection: The report (HANDOFF `## Report`) leaves out everything Task item 5 asked for. It gives no blocks= delta against 2,279,086,539, no bits-per-value figures, no comparison to pef_vpack32_sbd_res / pef_vpack32_sbd for "do the gains add", no pef reference, no dense-simdbp ratio, and no statement of the read-path cost. It does not check superblocks= against bic_pfor32_sbd (it is equal: 442,673,956 / 335,662,805 / 247,531,755, which I checked in results.tsv, not the coder). It does not mention that the result fell outside the predicted range. "Larger superblocks increased block bytes" is reported as an observation without saying that the block level now depends on S, which is a new property of this format.
   would settle it: Planner-written deltas and verdicts, computed from results.tsv as above, plus the read-path statement Task 5 required.
   severity: medium

3. claim: bic_pfor32_sbd_res is the new current best at 32/1, 64/1 and 128/1 (2.569 / 2.533 / 2.501 GB).
   objection: That is true only for the bare layout with no access aid. Without a directory, reading one block value now needs four steps. (a) Decode the BIC positions. (b) Count the distinct occupied superblocks before the posting, across the whole term, to get its rank. (c) Decode that superblock maximum from the pef_vpack32 stream. (d) Decode the patched chunk, which means summing the widths of earlier chunks to find its offset, then applying exceptions. decode_blocks (bic_pfor32_sbd_res.rs, lines 42-60 of the new file) does this as one sequential pass over the term. That is a whole-term decode, with a value that depends on a superblock read. The +188 MB directory from 20261216-06 is larger than the 32/1 saving (153 MB) and far larger than the 128/1 saving (26 MB). So "with aid" this format may not beat bic_pfor32_sbd_dir by as much as the bare numbers suggest. The directory may also need extra fields for the superblock rank.
   would settle it: Keep the "no access aid counted" label on the Current best row, and say explicitly that a value read now depends on the superblock maximum and its rank. Measure a _res + directory variant before claiming a "with aid" best.
   severity: medium

4. claim: The 128/1 gain (-26.0 MB, -0.138 bits per value) is a real improvement.
   objection: At 128/1 the saving is 1.0 % of the total (2,526,618,294 → 2,500,637,523). The wall time rose 22 % (162.7 → 198.8 s), which hints at a heavier decode, although wall_s is not a decode measurement and decode_proxy_ns is NA. Any wording that suggests the format is "better" rather than "smaller" is unsupported. At this geometry the size gain is small enough that a modest decode cost could outweigh it in real search.
   would settle it: Label the result as size only, and run a decode-proxy measurement against bic_pfor32_sbd before any trade-off claim.
   severity: medium

5. claim: The result shows how residuals and patching combine for this index (implicitly, in general).
   objection: Only one dataset (bp_spladev3) was tested, with one document order (BP) and block size 1. Residual-0 rates of ≥ 31 / 23 / 17 % depend on BP clustering of similar values within a superblock. The shuffled grids in ~/data contain superblocks only, so the effect is untested under any other ordering. Super-additivity may be an artifact of BP order.
   would settle it: Scope the claim to BP-ordered SPLADE v3 at block size 1, or run the same pair (bic_pfor32_sbd vs _res) on a second ordering or dataset.
   severity: medium

6. claim: The ratio against dense SIMDBP (about 0.064-0.069x) shows how much smaller this is than Parker's baseline.
   objection: The simdbp rows (results.tsv rows 8-10: 39.19 / 37.49 / 36.44 GB) are dense SIMDBP at block size 1 over all 8.8M documents. Parker does not use that layout; his operating point is 8-document blocks. A ratio against it flatters every sparse format at block size 1. It shows that dense packing is the wrong layout at block size 1. It does not show that this method beats Parker's system.
   would settle it: Quote ratios against pef and bic_pfor32_sbd at the same geometry as the headline, and label the dense-SIMDBP ratio as "dense layout at block size 1, not Parker's operating point".
   severity: low

7. claim: "The combination is ours, at block size 1."
   objection: Storing each value as an offset from a per-segment reference, with outliers patched as exceptions, is PFOR itself. PFOR stands for Patched Frame-Of-Reference (Zukowski, Heman, Nes & Boncz 2006). Using the maximum instead of the minimum as the reference is Parker's residual idea, which is credited separately. What is actually new is narrow: taking the reference from a separately stored superblock-max level that is already needed for pruning. The wording should say that and credit PFOR as frame-of-reference with patching, not just as "patched coding".
   would settle it: Reword the novelty line to: "Parker's max-relative residuals applied as the frame of reference in PFOR, with the reference shared with the pruning superblock level."
   severity: low

8. claim: The round trip and byte accounting are complete.
   objection: I found no defect. bs1_bench lines 283 and 355-356 round-trip every term at every S and count enc.blocks.len() plus enc.superblocks.len(), all rows are "yes", and rc is 0. Two weaknesses remain. (a) The per-term term dictionary and stream-length metadata are excluded (excl_term_dictionary), as in every row, so the comparison is fair but the absolute sizes are understated. (b) The unit test proving the block stream equals BicPfor32Sbd.encode(residuals) feeds residuals of 0 to a writer that was designed for values 1..=255. Width-0 chunks are therefore a new path in bic_pfor32_sbd::write_values (zero_width test only), never exercised by the original format. It is covered on the full data only through this format's own encoder/decoder round trip, which design_decisions.md says does not verify a format.
   would settle it: An independent decoder check, for example a scalar reference decoder built from the layout description, run on a sample of real terms with width-0 chunks and capped-exception chunks.
   severity: low
