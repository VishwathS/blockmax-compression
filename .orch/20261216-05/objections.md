OBJECTIONS 20261216-05
1. claim: the coder's report says "All savings came from the superblock data. Block data stayed at 2279086539 bytes across all three runs."
   objection: The attribution is backwards. results.tsv shows superblocks= for bic_pfor32_sbd (442,673,956 / 335,662,805 / 247,531,755) is byte-identical to bic_vpack32_sbd (20261216-03). The whole gain is in blocks=: 2,326,112,422 → 2,279,086,539, which is -47,025,883 B at every geometry. The differences between geometries come from the superblocks, but that was already true of the baseline. If this sentence is copied into NOTEBOOK or the morning summary, the record will credit the wrong component.
   would settle it: The planner restates the finding from results.tsv as "block values -47.0 MB (exact, same position bytes), superblocks unchanged" and does not quote the report sentence.
   severity: high
2. claim: patched packing lowers the block values from 7.36 to about 7.11 bits per value.
   objection: The 47.0 MB difference is exact, because the position prefix is byte-identical (checked by test) and superblocks are identical. Both absolute bits-per-value figures are estimates from a chain of subtractions: 945,226,908 = 2,326,112,422 - 1,380,885,514, and 1,380,885,514 itself comes from pef_vpack32 minus an estimated PEF position size of 1,139,473,723 (NOTEBOOK.md:359, 519). Reporting "7.11 bits" as measured would overstate it. Only the delta of -0.25 bits per posting (47,025,883 × 8 / 1,500,950,638) is measured.
   would settle it: Write v as "estimated (by subtraction)" and record the delta separately as measured. Or have the bench report the byte length of the values part directly.
   severity: medium
3. claim: the mechanism is that the "long upper tail is concentrated in a few values per chunk" (hypothesis 2).
   objection: The mechanism was not observed. The task says width and exception counts are "not available". The saving came in at 47 MB, about half the 86.3 MB central prediction and closer to the low end of the predicted range. We don't know if it came from a few chunks with large drops or many chunks with drops of about 1 bit, or how often the 15-exception cap or the +4-bit header cost bound the result. The success rule (≥27 MB means "exceptions worth it, next try patched residuals and 128-value chunks") then drives the next tasks without the mechanism behind it.
   would settle it: An offline histogram (chosen b minus max width, e per chunk, how often the cap is hit) from a test or example on the smoke grid, or a sample of real terms, before planning the 128-chunk and residual follow-ups.
   severity: medium
4. claim: bic_pfor32_sbd is the new smallest index and the "current best" at 32/1, 64/1, 128/1.
   objection: It is a size-only result. decode_proxy_ns is NA. The layout has three extra costs on the read path. (a) Chunk bit offsets now depend on both b and e (len·b + e·(13-b)), so finding chunk k takes a prefix sum over k header bytes with a data-dependent multiply. (b) One value's exact value needs a linear scan of the chunk's exception list, which is a branch. (c) Values >255 can't occur, but the high part is read with variable width 8-b, so a SIMD unpack becomes unpack plus a scalar patch loop. None of this is measured, and earlier work in this program found that byte compatibility ≠ equal speed. "Best" should be qualified as "smallest bytes; speed unknown".
   would settle it: Record the claim as size-only and provisional. Before calling it a candidate for Parker's index, run a decode micro-benchmark of baseline vpack32 against pfor32 on the same terms (full-term and single-chunk access).
   severity: medium
5. claim: the result shows patching helps block-max values in general.
   objection: There is one dataset (bp_spladev3), one doc ordering (BP), and block size 1 only. Under BP ordering, similar documents sit next to each other, which shapes the width of each 32-value chunk's max and how many exceptions it has. With shuffled order, the chunk max is set by the global tail more often, and the trade-off between exceptions and width could change in either direction. Values in the shuffled data (superblocks only) were not tested.
   would settle it: State the scope ("bp_spladev3, BP order, x/1") in the finding, or repeat on a shuffled ordering or on block sizes >1 before generalizing.
   severity: low
6. claim: the index totals are a full accounting (e.g., 2,614,749,344 B at 64/1).
   objection: Rows are tagged excl_term_dictionary. The new format, like the baseline, has no directory to locate the values part or a chunk. The start of the values part is found only after decoding all BIC positions for the term. So a reader can't find one document's value without decoding the term's whole position stream. This is shared with the baseline, so the comparison stays fair, but the "smallest index" total leaves out what real search access would cost.
   would settle it: Note in the finding that both formats leave out the term dictionary and any chunk or offset directory, and that the comparison holds only between formats with the same missing parts.
   severity: low
7. claim: the comparison to SIMDBP (36.4–39.2 GB) shows a large compression ratio for this method.
   objection: The ratio to dense SIMDBP (20261215-08) mostly reflects sparse vs dense storage, not this task's change. This task's contribution is -1.7% (128/1) to -1.8% (64/1) against bic_vpack32_sbd. Leading with the SIMDBP ratio would overstate what patching contributed.
   would settle it: Report the delta against bic_vpack32_sbd first (-47.0 MB, -1.8% at 64/1), with the SIMDBP ratio given only as context.
   severity: low
8. claim: the technique is ours.
   objection: The task cites PFOR (Zukowski et al. 2006) and OptPFD (Yan, Ding & Suel 2009). The exception layout (5-bit index plus high bits, stored after the low bits) is essentially NewPFD/OptPFD-style patching. The only new part is applying it to block-max values at block size 1. That is fine, but the NOTEBOOK and method catalogue should say "known technique applied to block maxima", not "new method".
   would settle it: The method catalogue entry cites PFOR/NewPFD/OptPFD and says what was adapted.
   severity: low

Checks made with no objection: the job rc was 0; all three rows round-trip "yes" (the bench checks every term at every geometry, bs1_bench.rs:7, 283); the hard bound holds (2,279,086,539 ≤ ~2,349.6 MB); blocks= is identical across geometries; superblocks= equals the baseline exactly; the diff touches only the format file, the registry, and visibility and a refactor in bic_vpack32_sbd, and a test checks the position bytes are identical; the width search starts at the widest width and only accepts a strictly smaller cost, so ties go to the larger b (and the e>15 cap is exercised by the 16×1/16×255 test, where b=1 would otherwise win); the bit writer can't overflow with b=0 and an 8-bit high part (≤15 pending bits in a u16).
