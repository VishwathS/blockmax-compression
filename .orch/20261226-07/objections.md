OBJECTIONS 20261226-07
1. claim: The packed alternating layout with skip entries is slow (1025.81 / 444.81 us, 2.41 / 1.71 x), so it gets no second round.
   objection: This measures one untuned reader. It has no AVX2: chunks are unpacked with 64-bit loads and BMI2 `pdep`, all 32 postings are decoded to use a few, and dense bytes go through a plain zip loop. The maxima pass takes 169.14 us against 83-87 us for t56_bitmap_sizes and nibbles_implied. The notebook's own default (question 38) says a layout is not rejected or ranked on time until its reader has had similar tuning; tuning alone took sb_containers from 695 to 326 us. The task's 1.50 x stop rule conflicts with that.
   would settle it: A profile splitting searches, chunk unpack and dense adds, or a tuned reader. Until then write "this reader misses", not "the layout is slow".
   severity: high
2. claim: This tests how fast Parker's compressed-sparse pointer can be once one superblock is reachable.
   objection: Nobody has read the paper. The 65,536 regions, chunks of 32, the 5-byte entry and the split are all ours. `encode_region` still calls `split(region, PRICE)` with price 2, although each chunk now also pays a 5-byte entry and 2-byte padding, and the price never considered read cost. The original alt_dense_packed_sparse bytes have no timed reader at all.
   would settle it: State the result as "our variant". Time the unchanged bytes (the step back already plans this) and try at least one other split price.
   severity: medium
3. claim: Superblock reads dominate, likely from three searches per read plus unpacking 32 postings to use a few.
   objection: Nothing was profiled. The maxima pass does no searches and is still twice as slow as other layouts', so at least part of the cost is something else (per-chunk unpack, the larger superblock level). The prediction missed badly (A 500-850 predicted, 1025.81 measured; C 220-380, 444.81) and has no tested explanation.
   would settle it: Counters or timers for chunks decoded per read, postings used per chunk, and search time.
   severity: medium
4. claim: The timed reader's answers are correct.
   objection: "Round trip yes" uses the plain decoder `decode_row`, not the timed reader. On real data the timed reader is checked only through the answer hash, at 64/1, over kept terms and queried superblocks. Its chunk search and cache logic is otherwise tested on synthetic lists only. The reader tests do pass (readers.log).
   would settle it: Compare the timed reader with the full decode for every occupied superblock of real terms, the longest included.
   severity: low

