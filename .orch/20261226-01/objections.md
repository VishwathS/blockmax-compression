OBJECTIONS 20261226-01
1. claim: Storing residuals (superblock maximum minus value) in containers saves 68.2 MB (2.1 %) at 64/1 over sb_containers_packed.
   objection: The task changed two things at once, and the other one probably explains the whole gain. A one-document superblock's value equals its stored maximum, so packed could drop it with no residuals and no width. NOTEBOOK.md line 1360 estimates that alone at about 170 MB; the task text's arithmetic says 135 MB (both assume about half the superblocks hold one document, which is not counted). Either figure is larger than the measured 68 MB net. That would make the residual idea itself, widths included, a loss of roughly 67 to 102 MB (estimated). "Packed without singleton values" would be about 3.02 to 3.06 GB, smaller than 3.123 GB. The report says the two effects were not measured separately.
   would settle it: Count one-document superblocks and their value bits, or run packed with singleton values omitted and compare res against that. Until then, make no claim about the sign of the residual saving.
   severity: high
2. claim: Residual values make document reads 28 % (A) and 34 % (C) slower, so the layout does not fit (1.50 x / 1.23 x).
   objection: This times one untuned reader, not the layout. Values::next is a scalar per-value loop with a subtraction. read() has a k == 1 branch that the code's own load() comment calls hard to predict. Entering a chunk adds a pass over widths held in the document level (sb_containers_res.rs, State::load). None of this was profiled. Packed was also timed in another run with a scalar maxima pass, so cache state before the document reads may differ. The same night showed reader tuning alone changing a layout's time about 2 x.
   would settle it: Time res, packed and packed-without-singletons in one session, with document readers of equal tuning, plus a chunk-entry versus per-read time split.
   severity: medium
3. claim: Size win, meeting the success bar (3.123 GB against at most 3.13 GB).
   objection: It clears the bar by 7 MB. The predicted value was 3.07 GB, so the saving against packed was 68 MB instead of about 120 MB, roughly 44 % short. At 128/1 the gain is 37.0 MB (1.24 %), under the 2 % rule. "Inside the predicted range" hides that an assumption was wrong: either the singleton share or the residual bits saved.
   would settle it: The split in item 1, recorded as a prediction miss with its cause.
   severity: medium
4. claim: The query median (636.77 us) compared with packed's 748.44 us.
   objection: Anyone reading timing.tsv will see res as 112 us faster. That comes entirely from the maxima reader (88 us AVX2 against 316 us scalar) on identical superblock bytes. The document reads are 119 us slower at A (548.09 against 429.39).
   would settle it: Quote only superblock_median_us against packed, or rerun packed with the sb_containers_simd maxima pass.
   severity: low

