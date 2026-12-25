id: 20261225-02
expected_minutes: 8
hard_limit_minutes: 24
geometry: 32/1,64/1,128/1

Format name to register: `bic_huff_sbd` (file `src/bs1/formats/bic_huff_sbd.rs`).
Benchmark: `bs1_bench --format bic_huff_sbd --sb 32,64,128`.

1. Question. How many bytes do our packed value chunks leave on the table, compared with a per-term Huffman code? Values
   are about half of the smallest index and we have no entropy-coded reference for them. This row is a yardstick for
   value coders, not a proposed layout.

2. Hypothesis and mechanism. A Huffman code gives frequent values short codes and rare values long ones, so it follows
   the real distribution of a term's values. Packing charges every value in a chunk the same width apart from its
   exceptions. Small values are common here (27 % of postings are below 16), so Huffman should win. It ignores the
   order of the postings, so if neighbouring values are strongly alike, chunk packing recovers part of that gap.

3. Prediction, written before the run. The entropy of the value histogram over all terms together
   (`results/bs1/study.tsv`) is about 6.83 bits, a hand calculation from its bit-length classes. A code per term cannot
   have a higher entropy on average than one shared by all terms. Guess for the per-term entropy: about 6.55 bits,
   plus about 0.03 for whole-bit codes and at most 0.02 for the code tables, so about 6.6 bits against about 7.11 for
   patched chunks (estimated by subtraction).
   Block level: about 96 MB smaller. blocks= about 2,183 MB (range 2,127 to 2,240) against 2,279,086,539 for
   `bic_pfor32_sbd`, the same at every S. superblocks= exactly 442,673,956 / 335,662,805 / 247,531,755.
   Total about 2,626 / 2,519 / 2,431 MB. At 128/1 that would be below the bare best (2,500,637,523 B); at 64/1
   (2,533,138,152 B) it would be close to a tie.

4. What changes, what stays fixed. Baseline: `bic_pfor32_sbd` (20261216-05). Only the block-level value stream changes.
   After the unchanged position bytes, a non-empty term stores: one byte M (its largest value); the code lengths of
   values 1..=M as 4-bit numbers, two per byte, 0 = value not used; then one canonical Huffman code per posting in
   posting order, padded to a byte at the end of the term. Code lengths are limited to 15 bits and optimal under that
   limit (package-merge). A term with a single distinct value uses length 1. The decoder rebuilds the codes from the
   lengths; a lookup table built per call is fine. Positions and the superblock level are unchanged. No fallback to
   another coder and no use of the superblock maxima.
   Unit tests: empty term; one posting with value 1 and with 255; one distinct value many times; all 255 values equally
   often; very skewed counts (Fibonacci-like) that would need more than 15 bits without the limit; code lengths satisfy
   the Kraft equality when there are at least two symbols; random lists; the position prefix and superblocks equal
   `bic_pfor32_sbd`; blocks= identical for S = 32, 64, 128; a flipped code bit changes the decode.

5. Measurement and baseline. Exact bytes and round trip of all terms. Lead with the blocks= difference from
   `bic_pfor32_sbd` in MB and bits per value (difference x 8 / 1,500,950,638), then the bare best `bic_pfor32_sbd_res`
   at each S, then dense `simdbp` and `pef`. The benchmark has no counters, so the share of the code tables is only
   bounded: at most 129 bytes x 28,638 terms = 3.7 MB.

6. Success (as a measurement): round trip on all terms, superblocks= exact, blocks= identical at every S. If it saves
   more than 52 MB (2 % of the 64/1 total), packed chunks are a weak baseline for values and earlier value gains should
   be described that way. If it saves less than 20 MB or loses, neighbouring values are alike enough that chunk widths
   already capture most of it. Above 2,240 MB: check the code construction first. State in the report that
   it has no way to reach a value without decoding the term's codes from the start, and that this is an upper bound on
   the per-term entropy, not a lower limit for coders that use context. Stop: no residuals and no context models here.

7. Run time. The baseline took 163 s; bit-serial decoding of 1.5 billion codes adds to that, so planned 8.

