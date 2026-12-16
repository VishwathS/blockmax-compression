# HANDOFF

Three sections. The planner writes only `## Task` and `## Decision`; the coder's report is copied into `## Report`
by the orchestrator (the coder never edits this file). The orchestrator reads the `key: value` lines exactly as
shown, so keep them at the start of a line. When a new task starts, the orchestrator copies this whole file to
`handoffs/<task id>.md` first.

## Task
id: 20261216-05
expected_minutes: 8
hard_limit_minutes: 24
geometry: 32/1,64/1,128/1

Format to register: `bic_pfor32_sbd` (new file `src/bs1/formats/bic_pfor32_sbd.rs`, plus `pub mod bic_pfor32_sbd;`
and an `ALL` entry in `src/bs1/formats/mod.rs`). Job: `JOB_CMD="bs1_bench --format bic_pfor32_sbd --sb 32,64,128"`,
`EXPECTED_MIN=8`.

Plain description. Same as the current best `bic_vpack32_sbd` (block positions in binary interpolative coding,
superblock positions derived, both levels' values in 32-value chunks), with ONE change: the block-level values use
patched packing. Today every 32-value chunk is packed at the width of its largest value, so one value of 200 forces
8 bits on 31 values that may fit in 5. Patched packing picks a smaller width b for the chunk and stores the few values
that do not fit as "exceptions" (their position in the chunk plus their missing high bits). Method family 1 (value
coding), on the largest component of the index (block values, about 1.38 of 2.66 GB at 64/1, estimated). This is step
back 2026-12-16 (after 9 tasks) "Next tasks" item (1), followed as written; 20261216-04 (per-term choice, a tie) gives
no reason to deviate and itself pointed to combining features inside one format.
Known technique: PFOR (Zukowski, Heman, Nes & Boncz 2006) and OptPFD (Yan, Ding & Suel 2009) pick a frame width per
block and patch exceptions; here applied to block-max values (not gaps) at block size 1, with 32-value chunks so the
only difference from the baseline is the exception mechanism.

Exact layout of the block stream (`blocks`):
1. The position part, byte-identical to `bic_vpack32_sbd`: u32 posting count, then per 128-posting block the two
   varints and the BIC payload. Reuse the existing code: you may change the visibility of the position helpers in
   `bic_vpack32_sbd.rs` (for example `pub(super)`) or move them into a shared helper, but `bic_vpack32_sbd`'s bytes
   and its existing tests must not change.
2. Chunk headers: one byte per 32-value chunk (in posting order; the last chunk may be shorter): low nibble = b, the
   packing width (0..=8), high nibble = e, the number of exceptions in the chunk (0..=15).
3. One continuous least-significant-bit-first bit stream for the whole term, padded with zero bits to a byte only
   once at the very end. For each chunk in order: first, for every value in the chunk, its low b bits (b may be 0,
   then nothing); then its e exceptions in ascending index order, each as a 5-bit index within the chunk followed
   by (value >> b) in (8 - b) bits. A value is an exception exactly when value >= 2^b (b = 8 never has exceptions).
   Decode: value = low bits | (high part << b) for exceptions, low bits otherwise.
4. Width choice per chunk (encoder only, not stored): among b in 0..=8 whose exception count is <= 15, take the b
   with the smallest bits = len * b + e * (5 + 8 - b); ties go to the LARGER b (fewer exceptions). b = width of the
   chunk max (e = 0) is always allowed, so a solution always exists.
Superblock stream (`superblocks`): unchanged, exactly `bic_vpack32_sbd`'s (`pef_vpack32::write_values` over
`superblock_maxima`). `decode_superblocks` must read only the position part of `blocks` and the superblock stream,
as bic_vpack32_sbd does.

1. Question: at block size 1, how many bits per block value does patched packing in 32-value chunks save compared
   with max-width packing (7.36 bits per value, estimated), and does it move the smallest index at 32/1, 64/1, 128/1?
2. Hypothesis and mechanism: max-width packing pays the width of the largest value for all 32 values. SPLADE
   impacts have a long upper tail, so many chunks have one to three large values over a body that fits in 1-2 fewer
   bits. Dropping the width by d bits saves 32d bits and costs (5 + 8 - b) = 7-10 bits per exception, so it pays when
   a chunk has fewer than about 3d large values. Against that, the header grows from a 4-bit width to an 8-bit
   byte (+4 bits per chunk, +0.125 bits per value). Earlier evidence: max-width chunks average about 7.2 bits, close
   to the independence bound (about 7.7), so local correlation is weak and the gain must come from the tail, not
   from neighbours. Because the block level does not depend on S, blocks= must be identical at every geometry.
3. Prediction (written before the run). Values part v (bits per block value, header included, estimated by
   subtraction as before: (blocks - 945,226,908) x 8 / 1,500,950,638): central 6.9 (range 6.4 to 7.4) vs 7.36.
   Central saving 0.46 x 1,500,950,638 / 8 = 86.3 MB, so totals about 2,682.5 / 2,575.5 / 2,487.3 MB (range of saving
   -11 MB worse to -180 MB better). Hard bound (a check, not a guess): the encoder can always pick the baseline width
   with no exceptions, which costs 4 more header bits per chunk, so blocks= <= 2,326,112,422 + 23.5 MB + one padding
   byte per term (at most about 2,349.6 MB). Superblocks= exactly equal to bic_vpack32_sbd's: 442,673,956 /
   335,662,805 / 247,531,755 B. blocks= identical at the three geometries.
4. What changes: only how block-level values are packed (header byte instead of width nibble, exceptions, one bit
   stream per term). Fixed: BIC positions (byte-identical), superblock maxima coding, chunk size 32, the benchmark,
   the CIFF, the interface. Do not apply patching to the superblock maxima, add residuals, change the chunk size, or
   add any directory in this task (each is a later, separate test).
5. Measurement: the benchmark's results.tsv rows (total_bytes, blocks=, superblocks=, bits_per_posting, round trip,
   wall_s). Baselines: bic_vpack32_sbd (20261216-03: 2,768,786,378 / 2,661,775,227 / 2,573,644,177 B; blocks=
   2,326,112,422), dense simdbp (20261215-08, the ratio for Parker), pef (the fair same-geometry reference). The
   frozen bench reports no histogram of chosen widths or exception counts; write "width and exception counts: not
   available" in the report rather than reading the CIFF in a test. decode_proxy_ns is NA: size and correctness only.
6. Success: all rows round-trip "yes", superblocks= equal to the baseline, hard bound holds. A saving of 27 MB or
   more (about 1 % of the 64/1 total) means exceptions are worth it and the next value tests are patched residuals
   and patching with 128-value chunks; a saving under about 5 MB means the tail is not concentrated in few values
   per chunk, and value coding needs context or entropy coding instead. Failure that teaches: superblocks= differs
   (decode or layout leaked into the superblock path) or the hard bound fails (width choice or accounting wrong).
   Stop: if the job fails, times out, or a round trip is "no", do not retry tonight; report.
7. Run time: bic_vpack32_sbd's bench took 153.2 s; the extra width search is 9 candidate widths per 32 values, cheap
   next to BIC. Expect about 3-4 min of benchmark plus start-up. Plan 8 min, hard limit 24 min. RSS under 100 MB.

Unit tests the coder adds (in the format file): empty term; one posting; 300 consecutive documents; postings at every
37th document; random postings at sb 32, 64, 128; for each, decode_blocks and decode_superblocks round-trip, the
position prefix equals bic_vpack32_sbd's bytes, and superblocks equal bic_vpack32_sbd's. Hand-checked chunks: (a) 31
values of 3 and one of 200 choose b = 2 with one exception, header byte 0x12; (b) all values 255 give b = 8, e = 0;
(c) a chunk where 16 values exceed the best small width cannot exceed 15 exceptions (b goes up); (d) a short last
chunk (for example 5 values); (e) a tie case resolves to the larger b. Also a size formula test: the length of the
values part equals chunks + ceil(sum of chosen bits / 8).

## Report
id: 20261216-04
branch: exp/20261216-04
commit: 8c37446
format: per_term_min

For each term, the encoder tries eight formats and keeps the one with the smallest combined block and superblock size. It stores both streams and prefixes the block stream with one byte identifying the format. The first candidate wins ties.

The release test gate (`nice -n 10 cargo test --release --offline`) passed. All four format tests passed, covering minimum size and round trips, ties, missing tags, and unknown tags.

The job finished with exit code 0 after 12 min 0 s. The benchmark measured 677.2 s for 28,638 terms on bp_spladev3.

| Geometry | Total bytes | Bits per posting | Round trip |
|---|---:|---:|---|
| 32/1 | 2768291900 | 14.7549 | yes |
| 64/1 | 2661626342 | 14.1863 | yes |
| 128/1 | 2573613928 | 13.7172 | yes |

From 32/1 to 128/1, block storage grew by 464,229 bytes while superblock storage shrank by 195,142,201 bytes. All geometries completed with zero round-trip failures. No work remains for this run.

## Decision
id: 20261216-04
decision: KEEP
reason: gate PASS, job rc 0, all rows round-trip yes, hard bound holds; negative result: only -0.49 / -0.15 / -0.03 MB vs bic_vpack32_sbd (a tie, prediction failed), bic_vpack32_sbd stays current best
claim: provisional
