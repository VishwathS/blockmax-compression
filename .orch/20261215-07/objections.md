OBJECTIONS 20261215-07
1. claim: sb_high_nibble makes the index smaller than pef, and 128/1 is its best geometry
   objection: The report never compares against pef. At 128/1 it is larger than pef: 3,020,765,762 vs 3,002,384,276 B (+18.38 MB, +0.61 %; results.tsv rows for 20261215-06 and -07). The report says "the smallest total was at 128/1", which reads like a win. The smallest measured index at any geometry is still pef at 128/1. sb_high_nibble beats pef only at 32/1 (-105.3 MB, -3.15 %) and 64/1 (-38.3 MB, -1.21 %), where pef itself is larger than at 128/1. So it does not improve on the overall best index.
   would settle it: Report "vs pef" for each geometry, with the sign. State that pef stays the best measured layout at 128/1 and overall. Record sb_high_nibble as "current best" only at 32/1 and 64/1, and only provisionally.
   severity: high
2. claim: Correction rates of 61 / 70 / 77 % explain the result (the mechanism)
   objection: Step 5 of HANDOFF.md says "the report must also give … the number of flagged postings". The report does not give it. The match with the prediction is to within about 0.01 % (64/1: 3,113,918,739 measured vs 3.114 GB predicted). But the prediction came from the same BS1_1 counts, so the match checks the arithmetic, not the mechanism separately. Without flag counts nobody can tell how the bytes split across the low, flag and high streams, or whether some per-term overhead is hidden.
   would settle it: Give flagged-posting counts and the byte size of each stream per geometry, from a unit test or summary.json.
   severity: medium
3. claim: The format is a realistic block-max index layout ("high bits at the superblock level, low bits at the block level")
   objection: To read one document's value you need: (a) the whole superblock PEF decoded first, then a walk to the right maximum (the `predictor` loop in sb_high_nibble.rs); (b) its flag bit; (c) if flagged, which happens about 70 % of the time, the number of flags set before it in the whole term to find its replacement nibble. The format stores no rank directory, so (c) means scanning every earlier flag in the term: O(position), not O(1). Any rank or sample directory that makes this fast would add bytes not counted here. That would eat into a margin of only 38 MB (1.2 %) at 64/1. With decode_proxy_ns NA, nothing measured shows the format can be used in search.
   would settle it: Store and count a per-partition flag-rank sample (for example, one u32 per PEF partition), then re-measure the totals. Also add a decode-proxy measurement before any "usable" claim.
   severity: high
4. claim: The baseline is fair (pef with one raw byte per value)
   objection: pef stores values as raw 8-bit bytes. That is a weak baseline for any value-coding change. The 1–3 % gain may come from any entropy-aware value coding at all, not from the superblock prediction. Packing values per partition at the width they need (already listed as rejected for now, NOTEBOOK.md line 122) or a simple entropy bound on values could beat it with no dependency on the superblock level. A cost of 5 + 4r bits with r ≈ 0.7 is barely below 8 bits: the "prediction" is wrong most of the time.
   would settle it: Compare against pef with per-partition bit-packed values, or at least the empirical entropy H(value) per term, at the same geometries.
   severity: medium
5. claim: NOTEBOOK "Current best per geometry" (model) stays valid
   objection: NOTEBOOK.md line 41 still lists "superblock high nibble 2,858,876,625 B, 0.078 x" at 128/1 as the best from the BS1_1 model. The task itself says that model leaves out the full superblock maxima, so it was never comparable. The measured honest version is 3,020,765,762 B, which loses to pef. The "vs SIMDBP" ratios (for example 0.083 x at 64/1) also divide a measured number by a SIMDBP model, because no measured SIMDBP row exists yet (NOTEBOOK.md open question 1).
   would settle it: Remove or mark as superseded the model rows for the high-nibble layout. Label every SIMDBP ratio "vs model" until task 08 produces a measured simdbp row.
   severity: medium
6. claim: Only one new format changed; pef and every other format are fixed
   objection: The diff refactors the shared src/lab/pef.rs (to_bytes, from_bytes, visit_postings now go through new helpers). The baseline pef rows come from commit f2c9793. pef was not re-run at 0471966. Byte-identity is only checked by small unit tests (`check()` compares prefixes on 3–9 postings at docs = 259).
   would settle it: Re-run `bs1_bench --format pef` at 0471966 and confirm the same totals (3,344,599,022 / 3,152,205,848 / 3,002,384,276), or show the existing full-data pef tests pass unchanged.
   severity: low
7. claim: The result holds for the method in general
   objection: It was measured only on BP-ordered bp_spladev3. BP ordering groups similar documents together, which likely affects how often a posting's high half matches its superblock maximum. In shuffled order, maxima are higher relative to typical values and corrections would rise, likely erasing the small 32/64 win. The result also depends on 8-bit quantisation.
   would settle it: Run on a shuffled-order CIFF (or a model on shuffled_128_8 superblocks), or scope the claim to "BP order, 8-bit SPLADE v3".
   severity: low
8. claim: The method is new or ours
   objection: Predicting the high bits and storing exceptions where the prediction fails is patched coding (exceptions in PFOR, Zukowski et al. 2006; OptPFD, Yan et al. 2009), combined with impact decomposition (Mackenzie et al. 2022) and Parker's suggestion. The task credits Parker and Mackenzie; the report credits no one.
   would settle it: Cite PFOR/patched coding, Mackenzie et al. 2022, and Parker in the finding.
   severity: low
