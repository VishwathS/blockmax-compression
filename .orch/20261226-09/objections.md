OBJECTIONS 20261226-09
1. claim: The uncompressed alternating layout is slow even with binary-searched headers (785.90 / 369.45 us), so it gets no second round.
   objection: One untuned reader, with no hand-written SIMD for the maxima or sparse loops, is being used to close the form of Parker's idea that the task calls the main one. Notebook question 38's default says not to reject on time before similar tuning. The cause is explicitly unmeasured (the report says "a guess").
   would settle it: A profile of region lookup, header search, stretch adds and sparse search, or a tuned reader. Otherwise record "this reader misses".
   severity: high
2. claim: Holding running totals in the headers gives the fast, near-random access the alternating idea promises.
   objection: The split is still the size-minimising one (price 3, exact for bytes), so it was never chosen for speed. Short stretches add headers to search and walk, and dense stretches add zeros. The maxima pass (155.45 us against 83-95 us for t56 layouts) reads a 720.6 MB superblock level from its start and uses no header search, so the change under test cannot affect it. The result says nothing about other splits or about the unread paper.
   would settle it: Counts of stretches, sparse postings and zero bytes touched per read, and one run with a split that favours fewer stretches. Label it "our variant".
   severity: medium
3. claim: A new measured row at 4,670,163,093 / 4,385,079,719 / 4,162,415,843 B.
   objection: These are the alt_dense_sparse bytes (20261224-05) by construction, so this is a speed result only and adds no size evidence. It is also beaten on both axes by the same night's t56_bitmap_sizes (4.146 GB, 345 / 183 us), 239 MB smaller and more than twice as fast. The report compares only with the older, larger t56_bitmap.
   would settle it: Catalogue it as a timing of an existing layout and name t56_bitmap_sizes and nibbles_implied beside it.
   severity: medium
4. claim: Superblock reads take 2.4 x (A) and 2.2 x (C) as long as t56_bitmap's, maxima 1.6 x.
   objection: These are cross-build ratios against a reader with AVX2 or SIMDBP paths for its groups. They reflect the two readers as much as the two layouts. The miss itself (1.85 / 1.42 x dense SIMDBP, A repeats 782-803 us) is far outside build drift and stands for this reader. Only 64/1 was timed.
   would settle it: Readers of comparable tuning in one binary. Make no claim for 32/1 or 128/1.
   severity: low
