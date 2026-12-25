OBJECTIONS 20261224-06
1. claim: "The loss shrank by about 4.0 times (319 + 80 = 399 MB at cutoff 64, 80 MB at 128), less than the predicted 6 times."
   objection: The arithmetic is wrong. 398,926,363 / 79,943,304 = 4.99, so the loss shrank about 5.0 times. The 4.0 is 318,983,059 / 79,943,304, which divides the improvement by the remaining loss. The gap from the predicted shrink (about 5.9 times) is much smaller than reported. 5.9 / 1.18 (the rise in per-posting loss) gives 5.0.
   would settle it: Recompute from the results.tsv rows of 20261216-05, 20261224-04 and 20261224-06, and correct the report before anything goes into the NOTEBOOK.
   severity: high
2. claim: The loss per duplicated posting rose from 9.5 to 11.15 bits, so a fixed cost per duplicated position "does not fully explain it".
   objection: There is an ordinary explanation the report does not raise. The second list holds 3.8 % of postings instead of 22.5 %, so its document gaps are about 5.9 times larger. That is up to log2(5.9) = about 2.6 more position bits per entry (estimated), even with BIC on clustered data. A fixed per-posting cost was never a sound assumption. First-list value savings also change with the cap, and nothing separates the two.
   would settle it: Count second-list position bytes, second-list value bytes and first-list value bytes at both cutoffs.
   severity: medium
3. claim: Impact clipping at these cutoffs costs space (size result negative).
   objection: This holds only for a layout that stores the position of every above-cap posting twice. NOTEBOOK question 21(b) already names a layout without the second position list. Mackenzie et al. 2022 aim clipping at search speed, which is not measured (decode_proxy_ns NA). The result also covers one dataset in BP order and two cutoffs, with no directory.
   would settle it: Word the claim as "this two-list layout is larger than bic_pfor32_sbd at cuts 64 and 128". Test the single-position-list variant before saying anything about clipping in general.
   severity: low
4. claim: The net loss is 11.15 bits per posting above the cut.
   objection: The denominator 57,383,123 comes from the task text's histogram and was not recounted on this run, as the report admits. The only record of the figure I found is in HANDOFF files (searched research/ for it). The byte difference of +79,943,304 is measured; the per-posting figure is derived from it.
   would settle it: A count of postings with v > 128 written by a test or example over the same input.
   severity: low

