# HANDOFF

Three sections. The planner writes only `## Task` and `## Decision`; the coder's report is copied into `## Report`
by the orchestrator (the coder never edits this file). The orchestrator reads the `key: value` lines exactly as
shown, so keep them at the start of a line. When a new task starts, the orchestrator copies this whole file to
`handoffs/<task id>.md` first.

## Task
id: 20261215-08
expected_minutes: 15
hard_limit_minutes: 45
geometry: 32/1,64/1,128/1

Format to register: `simdbp` (new file `src/bs1/formats/simdbp.rs`, plus `pub mod simdbp;` and an `ALL` entry in
`src/bs1/formats/mod.rs`). Job: `JOB_CMD="bs1_bench --format simdbp --sb 32,64,128"`, `EXPECTED_MIN=15`.

Plain description. Parker's format, measured instead of modelled. Each level of a term is one dense row: the
document level has one value per document (8,841,823 values, zero where the term has no posting), the superblock
level has one value per superblock (ceil(8,841,823 / S) values, zero for empty superblocks). Each row is cut into
groups of 256 values, and each group is bit-packed at the width of its largest value (an all-zero group has
width 0 and no payload). This is exactly what the crate's `SimdBp256` codec writes (byte-identical to Parker's
`compress`, checked against golden vectors). Every number we give Parker is "vs SIMDBP", and so far that number
is a model (BS1_1); this task turns it into a measured row. Idea: Parker's baseline (not a new method).

Layout (both vectors of `Encoded`):
- `blocks`: the bytes `SimdBp256` produces for the dense document-level row of the term (length = `docs`).
- `superblocks`: the bytes `SimdBp256` produces for the dense superblock row (length = ceil(docs / sb)), where
  entry i is the largest impact among documents i*sb .. i*sb+sb-1, or 0.
- Nothing else. Lengths are implied by `docs` and `sb`, which the decoder receives.

Implementation note (speed; correctness first). Materializing an 8.8 M-value u16 row per term, three times
(once per geometry), and decoding it back, is about 0.5 TB of memory traffic per geometry and may take tens of
minutes. Preferred: write the same bytes group by group from the sparse postings (an empty group = its width-0
header and no payload; an occupied group = fill a 256-value buffer, call the same kernel), and decode by walking
the group headers and unpacking only nonzero-width groups. This is allowed ONLY if a unit test proves that the
bytes equal `SimdBp256`'s own `encode` output on the dense row, for several synthetic terms: empty term, one
posting, postings in the first and in the last (partial) group, `docs` not a multiple of 256, a value of 255,
and a few hundred random postings over ~100 k documents; at all of sb = 32, 64, 128. If that is hard to get
exactly right, fall back to calling `SimdBp256` on the dense row (slower but correct by construction) and say so
in the report. Do not change `src/simdbp/` or any vendored kernel.

1. Question: what does Parker's SIMDBP format actually occupy at 32/1, 64/1 and 128/1 when stored and
   round-tripped by the frozen benchmark, and does it equal the BS1_1 model used so far for every "vs SIMDBP"
   ratio?
2. Hypothesis and mechanism: the BS1_1 model used the crate's own byte-count functions (`SimdBp256::headers_len`
   and `group_data_bytes`, examples/bs1.rs:186-191) with the same group rule, so real bytes should equal the model
   exactly, up to any per-row header the encoder writes that the model left out (expected none; the model's
   `headers_len(n)` already counts the row headers). SIMDBP is large at block size 1 because only about 18 % of
   256-document groups contain a posting, and each occupied group pays its full payload at its widest value
   (typically 32 bytes per group per bit of width, for 1-8 postings), so the document level is ~35 GB whatever S is.
3. Prediction (BS1_1 model, examples/bs1.rs; total / 1,500,950,638 postings x 8 = bits per posting):
   | geometry | blocks | superblocks | total | bits/posting | vs pef (measured) |
   |---|---:|---:|---:|---:|---:|
   | 32/1 | 35,033,663,968 | 4,156,108,448 | 39,189,772,416 | 208.88 | 11.7 x |
   | 64/1 | 35,033,663,968 | 2,454,686,464 | 37,488,350,432 | 199.81 | 11.9 x |
   | 128/1 | 35,033,663,968 | 1,406,459,296 | 36,440,123,264 | 194.22 | 12.1 x |
   Expected: blocks= identical at all three geometries and equal to the model to the byte; totals within 0.01 %
   of the model. Then: pef / SIMDBP = 3,152,205,848 / 37,488,350,432 = 0.084 x at 64/1 becomes a measured ratio,
   and sb_high_nibble at 64/1 = 3,113,918,739 / 37,488,350,432 = 0.083 x.
4. What changes: one new format only. Fixed: the frozen benchmark, the CIFF, the interface, `src/simdbp/`, every
   other format.
5. Measurement: the benchmark's results.tsv rows (total_bytes, blocks=, superblocks=, bits_per_posting, round
   trip, wall_s). Compare with the BS1_1 model rows above (checkpoints/BS1_1.md lines 39-41) and with the
   measured `pef` and `sb_high_nibble` rows. decode_proxy_ns is NA: size and correctness only. Report: the unit
   test that proves byte identity with `SimdBp256` (name and what it covers), and which path was used (sparse
   group writer, or dense row).
6. Success: all rows round-trip "yes"; blocks= equal at all three geometries; totals equal to the model or
   differing by an amount the report explains (for example a per-row header: 2 levels x 28,638 terms x h bytes).
   Failure that teaches: a difference that is not a multiple of 28,638 terms means the group rule or the width
   rule differs from the model (report the first term that differs, from a unit check on a few real-sized
   synthetic rows). Stop: if the job fails, times out, or a round trip is "no", do not retry tonight; report.
7. Run time: `pef` took 128.6 s and `sb_high_nibble` 157.5 s of benchmark time for three geometries. With the
   sparse group writer, about 4-6 min (each occupied group costs a 256-value pack and unpack; about 18 % of
   34,539 groups per term x 28,638 terms x 3 geometries). With the dense fallback, 15-30 min. Plan 15 min, hard
   limit 45 min. Memory: under 100 MB RSS (sparse) or about 40 MB per dense row buffer.

## Report
id: 20261215-07
branch: exp/20261215-07
commit: 0471966
format: sb_high_nibble

The format uses partitioned Elias–Fano to encode positions and stores each nonempty superblock’s full maximum score. It packs the low four bits of every score and uses the maximum’s high four bits as the prediction. A flag marks each mismatch, and only mismatches need explicit high bits.

The orchestrator’s `nice -n 10 cargo test --release --offline` gate passed with zero failures and one ignored test.
The job finished successfully in 3 min 0 s (exit code 0). The benchmark measured 157.5 s on bp_spladev3.

| Geometry | Total bytes | Bits per posting | Round trip |
|---|---:|---:|---|
| 32/1 | 3239309726 | 17.2654 | yes |
| 64/1 | 3113918739 | 16.5970 | yes |
| 128/1 | 3020765762 | 16.1005 | yes |

Larger superblocks increased block storage, but savings in superblock storage outweighed that increase at both steps. The smallest total was at 128/1. All planned runs completed.

## Decision
id: 20261215-07
decision: KEEP
reason: gate PASS, job rc 0, all three rows round-trip yes, superblock bytes equal pef's; -105/-38/+18 MB vs pef as predicted (within 0.01 %)
claim: provisional
