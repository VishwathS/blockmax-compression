OBJECTIONS 20261225-12
1. claim: 0.765 / 0.693 x dense SIMDBP: at 3.456 GB it is faster than dense SIMDBP and than the larger timed layouts.
   objection: Only this layout got a hand-written AVX2 reader. t56_bitmap (357 / 195 us) and t56sb_containers (465 / 245 us) have not had that effort, and the SIMDBP reader is a frozen reconstruction of Parker's decompressor, not Parker's code. The ranking may reflect reader effort rather than layout. The report itself says a SIMD reader might speed up t56sb_containers too. "Meets the target in this replay" is supported; "this layout is faster than those" is not.
   would settle it: The same vectorised steps applied to t56sb_containers (and to T56 and SIMDBP where they apply), all timed in one binary and session.
   severity: high
2. claim: "2.1x and 2.6x faster; the scalar reader, not the layout, missed the target."
   objection: 695 / 468 us (maxima 323, documents 372) come from an older SIM2.md build whose dense SIMDBP was 439 / 267 us, not 425 / 260. research/timing.tsv has no sb_containers row at all. The direction survives normalising by each build's SIMDBP (1.58 to 0.765 at A), but the factors and the per-part savings are cross-build numbers.
   would settle it: Time sb_containers, sb_containers_simd and simdbp alternately in one session.
   severity: medium
3. claim: The result shows where the time was lost, and the vectorisation explains the gain.
   objection: It beat the prediction by a wide margin (A 325 vs 460, range 410 to 530; maxima 87 vs 130; documents 238 vs 330). The gain was not split between the three vectorised loops (maxima, bitmap values, count sums), so the mechanism is not measured. Matching hashes (same as tasks 09 to 11) make wrong answers unlikely. They do not say which loop matters or whether it carries to other layouts.
   would settle it: Three replays, each with one loop returned to scalar.
   severity: medium
4. claim: "Fits the +10 % latency budget."
   objection: This is a lab replay of kept terms only, 64/1 only, with only the query terms' data loaded, against a stored SIMDBP median. It says nothing about search latency, 32/1 or 128/1, or other hardware. The reader needs AVX2 and falls back to the scalar reader that misses the target.
   would settle it: End-to-end search at A and C with this reader and with SIMDBP.
   severity: medium
5. claim: Smallest layout that fits.
   objection: True only among layouts that have a timed reader and fit. sb_containers_packed (3.191 GB) has no tuned reader, and the bare bic_pfor32_sbd_res (2.533 GB) is untimed, so this is not evidence that nothing smaller can fit.
   would settle it: Word it as "smallest timed layout that passes"; time a tuned packed reader.
   severity: low
6. claim: A new reader result.
   objection: Table-driven pshufb expansion of bitmap slots is a standard SIMD technique, and SIMD container decoding is established in Roaring work (Lemire et al.). It should be cited, not presented as a finding about the method. Size is unchanged, so this is a read-path change only, not compression.
   would settle it: Add the citation and label it "speed only".
   severity: low

