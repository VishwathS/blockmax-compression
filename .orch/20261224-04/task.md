id: 20261224-04
expected_minutes: 6
hard_limit_minutes: 18
geometry: 32/1,64/1,128/1

Format name to register: `clip64_bic_pfor32_sbd` (file `src/bs1/formats/clip64_bic_pfor32_sbd.rs`).
Benchmark: `bs1_bench --format clip64_bic_pfor32_sbd --sb 32,64,128`.

1. Question. Does cutting each term's list in two at a value of 64 save space: one list with every document and its
   value capped at 64, and a second list with only the documents above 64 and the amount above it? This is item 3 of
   Vishwath's queue (term impact decomposition by clipping, Mackenzie et al. 2022), first of two cutoffs.

2. Hypothesis and mechanism. Capping bounds the first list's values to 6 bits (stored as value - 1, 0 to 63), so large
   values no longer widen the chunks around them. The price has two parts. Documents above 64 have their position
   stored twice, and in the first list they still pay about 6 bits just to say "at the cap". From the measured value
   histogram, 337,458,209 of 1,500,950,638 postings (22.5 %) are above 64. That is too many for the saving to cover
   the price, so I expect a loss in bytes. The method was proposed for faster search with tighter bounds, not
   for size; this run measures what that would cost at block size 1.

3. Prediction, written before the run (64/1). Positions of the first list are the same 945.2 MB as today (estimated by
   subtraction in 20261216-03). Values of the first list: 6.2 bits each, 1,163 MB, against 1,334 MB today, saving about
   171 MB. Second list: positions about 7 bits each (a 22.5 % subset is sparser), 295 MB; values about 6.2 bits, 262 MB.
   blocks= about 2,665 MB (range 2,560 to 2,790) against 2,279.1 MB for `bic_pfor32_sbd`, about +386 MB.
   Total about 3,108 / 3,001 / 2,913 MB at 32 / 64 / 128. blocks= is the same at every S. superblocks= is exactly
   442,673,956 / 335,662,805 / 247,531,755, unchanged.
   Hard bound for checking: first-list values cost at most 6.25 bits each (32 x 6 bits plus an 8-bit header per 32).

4. What changes, what stays fixed. Baseline: `bic_pfor32_sbd` (plain values, no directory). Only the block level
   changes. For each term, `blocks` is:
   - u32: byte length of the first list;
   - first list: `write_positions` over all postings, then `write_values` over min(value, 64) - 1;
   - second list: `write_positions` over the postings with value > 64, then `write_values` over value - 65.
   A value of exactly 64 is only in the first list. The second list may be empty (its count is then 0). Reuse
   `write_positions` / `positions` from `bic_vpack32_sbd.rs` and `write_values` / `read_values` from
   `bic_pfor32_sbd.rs` unchanged. The superblock level is byte-identical to `bic_pfor32_sbd` (full maxima, positions
   derived from the first list). Take the cutoff from one constant or const generic, so a second cutoff later is a
   small change, but register only cutoff 64 now.
   Decode: read both lists; for a document in the second list the value is 65 + stored amount, and the first list must
   hold the cap for that document; return an empty list if it does not, or if a second-list document is missing from
   the first.
   Unit tests: empty term; one posting with value 1, 63, 64, 65, 255; all values at most 64 (second list empty); all
   above 64; random; superblocks equal `bic_pfor32_sbd`; a corrupted second-list value changes the decode.

5. Measurement and baseline. Exact bytes and round trip of all terms. Lead with the difference from `bic_pfor32_sbd` at
   each S, then `sb_high_nibble` (the other value-splitting row, but on a different position code, so say so), then
   dense `simdbp`. No directory is counted, so do not compare with the formats that include one.

6. Success (as a measurement): round trip on all terms, superblocks= unchanged, blocks= identical at every S and inside
   the range. As a size method it succeeds only if it beats `bic_pfor32_sbd` by 2 % (52 MB at 64/1); a loss is
   expected and is still the answer. If blocks= is below 2,560 MB, suspect missing bytes first. Stop: nothing beyond
   this one cutoff; the second cutoff is chosen after the review.

7. Run time. About 4 minutes (two BIC lists per term; `bic_pfor32_sbd` took 163 s); planned 6.

