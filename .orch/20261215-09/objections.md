OBJECTIONS 20261215-09
1. claim: Plain 32-value packing beats `sb_high_nibble`, so superblock prediction "adds nothing on its own" (HANDOFF Task §3 framing).
   objection: At 32/1, where `sb_high_nibble` is strongest, the block-level gap is small. Blocks are 2,520,359,237 B against 2,535,135,065 B: 14.8 MB, about 0.08 bits per posting (7.36 vs 7.44), roughly 0.5 % of the total. The two ideas are also independent of each other. Prediction removes the high nibble, and packing exploits local scale, so they could be combined (packed residual after the superblock prediction). The run only shows that prediction alone is weaker than packing alone. It does not show that prediction adds nothing. The larger gaps at 64/1 and 128/1 (-94 MB and -146 MB total) are mostly because `sb_high_nibble` gets worse at those geometries, not because packing gets better.
   would settle it: A combined format at 32/1, prediction plus packed residual, compared with `pef_vpack32`. Until then, record "packing ≥ prediction alone at these geometries", not "prediction is useless".
   severity: high
2. claim: `pef_vpack32` is a usable block-max store at 2.88–3.20 GB.
   objection: The layout has no chunk-offset directory. To read the value at rank r, you first need the byte offset of its chunk, which is the sum of 4·w over every earlier chunk. That means scanning up to n/64 nibble bytes per lookup, after a PEF rank that is already a dependent lookup. The read loop is also scalar, bit by bit, with a branch per value (pef_vpack32.rs read()). In real search, either the per-lookup cost grows with the length of the posting list, or a directory is needed whose bytes are not in these totals.
   would settle it: Add a sampled offset directory (for example one u32 every k chunks), count its bytes in the bench, and measure a single-value read proxy. decode_proxy_ns is NA here.
   severity: high
3. claim: Coder report: "All savings came from the superblock data, as the block data stayed at 2520359237 bytes."
   objection: This is wrong or misleading. Against `pef`, blocks fell by 120,065,124 B (2,640,424,361 → 2,520,359,237), which is most of the gain. Superblocks fell by only 19.7, 12.2 and 7.1 MB. The task also required the report to state the identity "blocks = pef − n + nibbles + payload" and the derived v, and it does neither. v = 7.36 bits (inside the 6.6–7.9 range, central prediction 7.2, -120 MB vs the predicted -150 MB) can only be derived by the planner, and only by subtraction.
   would settle it: The planner restates the result from the results.tsv numbers. The prefix identity was checked against `pef` only on synthetic unit-test terms, not on the full data. Settle it by a full-data check, or by a blocks−n·1 B identity check against 20261215-06.
   severity: medium
4. claim: The gain comes from local (BP-ordering) correlation between neighbouring values.
   objection: The run does not separate the two explanations in Task §2: per-term scale (a whole low-impact term gets a small width) and BP neighbourhood correlation. Only one ordering (BP), one dataset (SPLADE v3) and one chunk size (32) were tested. `shuffled_128_8` exists only as grids, not as a CIFF, so the bench cannot run on shuffled order.
   would settle it: A per-term single-width variant (isolates the term-scale effect), a chunk-size sweep (16/64/128), and ideally a shuffled-order run.
   severity: medium
5. claim: About 0.080× dense SIMDBP (Task §3 ratio "given to Parker").
   objection: Dense SIMDBP stores every zero block at 1-doc block geometry, so the 12× ratio mostly measures sparsity, not this method. Parker's real comparison point is his hybrid (~2.5 GB; our ParkerHybridRepro gives 2.53 GB, CLAUDE.md), which is at a different geometry (128/8). Neither ratio supports "better than Parker's format". All totals also say excl_term_dictionary, so per-term metadata is missing from every row.
   would settle it: Report the ratio against `pef`/`sb_high_nibble` (sparse formats at the same geometry). State explicitly that the dense SIMDBP ratio does not compare with Parker's hybrid, and add per-term metadata bytes before any absolute claim.
   severity: medium
6. claim: Any implied speed or encode cost ("cheap scalar pass").
   objection: decode_proxy_ns is NA. wall_s 129.6 vs pef's 128.6 is whole-benchmark wall time (I/O, PEF, round-trip check), not decode speed. No speed statement is supported.
   would settle it: A decode proxy on the read path. Until then, a size-only claim.
   severity: low
7. claim: Round trip "yes" and the size test show the format is correct.
   objection: The unit test's size formula uses the same max-width/ilog2 rule as the encoder, and the full-data round trip uses our own decoder. Both are encoder-vs-own-decoder checks (design_decisions.md research-validity rule), not an independent check of the format. A wrong rule shared by both, such as an off-by-one width that wastes bits, would still pass while inflating size. I found no such bug: the widths are 1..8, the u16 pending buffer fits, and byte counts come from enc.blocks.len() / enc.superblocks.len() in bs1_bench.rs:355-356, so no bytes are left uncounted.
   would settle it: An independently computed width histogram × chunk count matching the payload bytes on a real term sample.
   severity: low
8. claim: The method is a new contribution of this loop.
   objection: This is standard binary packing / frame-of-reference with a per-chunk width (Lemire & Boytsov 2015; Anh & Moffat's word-aligned schemes). Packing each group at the width of its largest value is exactly Parker's SIMDBP rule, applied to postings instead of documents. The task text cites this, but the NOTEBOOK and any write-up for Parker must too.
   would settle it: The citation and the credit to Parker's SIMDBP rule carried into the NOTEBOOK method catalogue entry.
   severity: low
