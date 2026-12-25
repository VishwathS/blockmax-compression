OBJECTIONS 20261224-07
1. claim: Compressing the sparse postings saves 923 MB of blocks (-25.2 %), and "the 10 % block saving that would make compression worthwhile was met".
   objection: Two things changed at once: bit-packing, and the split price (3 bytes to 2). The 10 % criterion was written about compression, so it cannot be assessed for compression alone. This also breaks planner section 2 item 4 (change one thing at a time). No sparse-posting count, dense byte count or sparse bit cost was measured, so the predicted mechanism (about 17.1 bits, dense only above half occupancy) is untested. Agreement with the 2,850 MB prediction does not confirm it.
   would settle it: Counters for sparse postings, gap, value and header bytes and dense bytes under both formats, or a price-3 packed run.
   severity: medium
2. claim: The family "did not get below pef's 2,640 MB" (blocks +100.8 MB, total +146.3 MB at 64/1).
   objection: This is not a fair verdict on the family. Gaps run across dense stretches and each chunk of 32 takes the width of its largest gap, so one jump over a long stretch widens 31 other gaps. There is no patching, although the current best uses it. Dense stretches are raw 8-bit bytes, zeros included, while bic_pfor32 values cost about 7.11 bits (estimated). The split price is a fixed guess. 2,741 MB is an upper bound for this particular encoding.
   would settle it: A gap-width histogram per chunk, or a variant with patched chunks, before any statement about the family against pef.
   severity: medium
3. claim: The layout is comparable with pef and bic_pfor32_sbd_res as a size alternative.
   objection: A read must walk the stretch headers and prefix-sum gaps from the start of a 65,536-slot region, and this decoder unpacks the whole region. So one superblock cannot be located within the region without that work. It is also 765 MB (1.30 x) above the bare best and 146 MB above pef, so it wins on nothing measured. It must not be listed among formats with random access.
   would settle it: A counted in-region directory, plus a read-cost proxy.
   severity: low
4. claim: This is the alternating dense/sparse layout of the preprint.
   objection: It was built from a one-line description. The report does say "in the style of", and that wording has to survive into the catalogue. The result says nothing about the size of the preprint's method.
   would settle it: The preprint (morning question 12).
   severity: low

