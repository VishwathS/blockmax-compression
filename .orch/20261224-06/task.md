id: 20261224-06
expected_minutes: 6
hard_limit_minutes: 18
geometry: 32/1,64/1,128/1

Format name to register: `clip128_bic_pfor32_sbd` (file `src/bs1/formats/clip128_bic_pfor32_sbd.rs`).
Benchmark: `bs1_bench --format clip128_bic_pfor32_sbd --sb 32,64,128`.

1. Question. Does cutting each term's list in two at a value of 128, instead of 64, still cost space, and does the cost
   shrink in proportion to the number of documents stored twice? This is the second cutoff that item 3 of Vishwath's
   queue asks for (term impact decomposition by clipping, Mackenzie et al. 2022).

2. Hypothesis and mechanism. Every document above the cutoff has its position stored twice, and its first-list value
   still has to say "at the cap". At cutoff 64 that was 22.5 % of the postings and the net loss was 9.5 bits for each
   of them. From the measured value histogram, 57,383,123 of 1,500,950,638 postings (3.8 %) are above 128. If the loss
   per duplicated posting is about the same, the loss falls about six times. It should stay a loss, because patched
   chunks already keep large values apart without storing a second position.

3. Prediction, written before the run. Scaling: 57.38 M postings x 9.5 bits / 8 = 68 MB. Cross-check by parts
   (estimated): second-list positions about 9 bits each = 65 MB, second-list values about 6 bits = 43 MB, first-list
   values about 40 MB cheaper; net 68 MB.
   blocks= about 2,347 MB (range 2,309 to 2,400) against 2,279,086,539 for `bic_pfor32_sbd`, the same at every S.
   superblocks= exactly 442,673,956 / 335,662,805 / 247,531,755 at 32 / 64 / 128.
   Total about 2,790 / 2,683 / 2,595 MB.

4. What changes, what stays fixed. Baseline: `clip64_bic_pfor32_sbd` (20261224-04). Only the cutoff changes, 64 to 128.
   The layout is the same: u32 byte length of the first list; first list of all postings with value min(v, 128) - 1;
   second list of the postings with v > 128 with value v - 129. A value of exactly 128 is only in the first list.
   Superblock level unchanged. Preferred implementation: move the body of `clip64_bic_pfor32_sbd.rs` into functions
   generic over `const CUT: u8`, called by both formats, with the bytes of clip64 unchanged and none of its tests
   weakened.
   Unit tests: empty term; one posting with value 1, 127, 128, 129, 255; all values at most 128 (second list empty);
   all above 128; random; superblocks equal `bic_pfor32_sbd`; a corrupted second-list value changes the decode; clip64
   output is still pinned (for example by a small golden byte vector taken before the change).

5. Measurement and baseline. Exact bytes and round trip of all terms. Lead with the difference from `bic_pfor32_sbd` at
   each S, then from `clip64_bic_pfor32_sbd`, then dense `simdbp`. Give the net loss in bits per posting above the cutoff
   (blocks= difference x 8 / 57,383,123) next to the 9.5 bits at cutoff 64. No directory is counted.

6. Success (as a measurement): round trip on all terms, superblocks= unchanged, blocks= identical at every S and in the
   range. As a size method it succeeds only if it beats `bic_pfor32_sbd` by 2 % (52 MB at 64/1). If the loss per
   duplicated posting is far from 9.5 bits, the "duplicated positions" explanation is incomplete, and the report should
   say so. Two cutoffs do not prove a curve. Below 2,279 MB would be a surprise: check for missing bytes first. Stop: no
   third cutoff.

7. Run time. clip64 took 189 s in the benchmark, 4 minutes for the whole job; planned 6.

