OBJECTIONS 20261226-11
1. claim: QMX costs +206 MB (about 1.10 bits per posting) over patched gaps, "the exact price of the gap codec".
   objection: It is the price of this variant, which has a handicap that looks avoidable. Items are interleaved over 4 lanes and only trailing zero bytes are trimmed (push_gaps). A partly used last word holding 4 or more non-zero items therefore still stores lane 3, at least 13 B for 16-byte words or 25 B for 32-byte words. For example, 8 items of 3 bits take 13 B against 3 B of content. Cases of 40, 24, 20, 36, 28 and 12 items do not divide 128, so partial last words should be common across 11,740,764 blocks. By my rough estimate, not measured, this could be about 100 MB, a large share of the 206 MB. The trimming test covers only single-item words. Trotman's QMX is not normally cut into 128-gap blocks, so it does not pay this once per 128 gaps.
   would settle it: Count bytes in partial last words against ceil(items x width / 8) on the full data, or encode the tail with a sequential (non-interleaved) layout and re-measure.
   severity: high
2. claim: The row shows how QMX does on these gaps (Parker's codec now has a row).
   objection: Besides the 128-gap blocking, the encoder is greedy (smallest width whose next items fit, no lookahead or optimal parse). Width 0 is allowed only when every remaining gap in the block is zero, so a long run of consecutive documents in mid-block (common under BP order) must take a 1-bit or wider word. As I recall, the published QMX has a run selector usable anywhere in the stream; check this against the paper. The module says it was not checked against the author's code.
   would settle it: Compare with the author's code or the paper's selector table, and count words and zero runs per case. Until then call it "QMX-style, blocked, greedy; an upper bound", and do not mark QMX as tested.
   severity: medium
3. claim: "So pfor128_skip is better on both size and time."
   objection: The time gap is A +11.4 % and C +9.0 % (876.32 vs 786.97, 359.60 vs 330.05 us), from separate binaries in separate jobs. That is inside or below the project's own 1.04-1.16 borderline band. The maxima pass, same code and bytes, already differs by 3 to 4 % (70.4 vs 73.2 us at A). The superblock reads differ more (806 vs 713, 289 vs 257 us), but with one job each and no profile.
   would settle it: Time both alternately from one binary, several runs. Until then say "larger, and not faster".
   severity: medium
4. claim: QMX is faster than Simple16 "as the hypothesis said" (A -25 %, C -21 %).
   objection: The QMX timed reader has a hand-written SSE/AVX2 gap decoder; the Simple16 reader is scalar. The difference mixes codec and reader effort, and the QMX scalar path was not timed. The hypothesised mechanism (vector unpacking) is therefore not isolated.
   would settle it: Time QMX with GapDecoder::scalar() beside s16, or give s16 a vectorised or table-driven decoder.
   severity: medium
5. claim: Round trip on all terms and reader checks pass.
   objection: The full-data round trip uses decode_blocks, which calls GapDecoder::scalar(). The timed vector decoder is checked on unit-test inputs and through the replay answer hashes (equal to pfor128_skip's in timing.tsv), which cover only kept query terms and the superblocks read. It was not checked on all terms. This affects the trust placed in the timed path, not the byte counts.
   would settle it: Compare the vector and scalar decoders on every block of all 28,638 terms.
   severity: low
