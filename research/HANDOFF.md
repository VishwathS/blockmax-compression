# HANDOFF

Three sections. The planner writes only `## Task` and `## Decision`; the coder's report is copied into `## Report`
by the orchestrator (the coder never edits this file). The orchestrator reads the `key: value` lines exactly as
shown, so keep them at the start of a line. When a new task starts, the orchestrator copies this whole file to
`handoffs/<task id>.md` first.

## Task
id: 20261215-07
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format to register: `sb_high_nibble` (new file `src/bs1/formats/sb_high_nibble.rs`, plus `pub mod` and an `ALL`
entry in `src/bs1/formats/mod.rs`). Job: `JOB_CMD="bs1_bench --format sb_high_nibble --sb 32,64,128"`,
`EXPECTED_MIN=10`.

Plain description. Every impact is an 8-bit number; split it into a high half (top 4 bits) and a low half (bottom
4 bits). Inside one superblock, many documents' high halves might equal the high half of the superblock's maximum,
which is stored anyway at the superblock level. So the document level stores, per posting, only its low half
(4 bits) plus one flag bit "my high half differs from my superblock maximum's high half"; for flagged postings
only, a 4-bit replacement high half follows in a separate stream. Idea: Parker ("high bits at the superblock
level, low bits at the block level"), related to term impact decomposition (Mackenzie et al. 2022). BS1_1 sized it
with a model as the smallest layout (2.884 GB at 64/1); this task stores real bytes.

Layout (both vectors of `Encoded`):
- `superblocks`: byte-identical to the `pef` format's superblock level (Partitioned Elias-Fano over nonzero
  superblock indices, one byte per FULL 8-bit maximum). Reuse pef's code path so the bytes cannot differ.
- `blocks`: (a) the document positions as a Partitioned Elias-Fano list with the same partitioning as `pef`'s
  block level but WITHOUT the one-byte values; if `PartitionedEf::to_bytes` cannot omit values, add a
  positions-only serializer in `src/lab/pef.rs` without changing any existing behaviour or byte (the existing pef
  tests must still pass, and `pef` bytes must not change); (b) low halves, 4 bits per posting, packed two per
  byte, byte-rounded per term; (c) flag bits, 1 bit per posting, byte-rounded per term; (d) replacement high
  halves, 4 bits per flagged posting, byte-rounded per term. Stream lengths follow from the posting count (from
  the PEF header) and the popcount of (c); store any extra length field only if needed, and count it.
- Decoding the document level first decodes the superblock level (both vectors are available to every decode
  call) and uses `max >> 4` of the posting's superblock as the default high half. A superblock whose maximum is
  below 16 has default high half 0.

Why this task, and the catch it tests. Re-reading BS1_1's model (`examples/bs1.rs:379-388`) shows its 2.884 GB
stored at the superblock level only the HIGH half of each maximum, and only for maxima >= 16 (282 MB at 64/1),
not the full maximum. That is lossless only because the full maximum can be recomputed from the document level;
a search reading superblock bounds would get (high half x 16 + 15), a looser bound. So 2.884 GB was not a fair
comparison with `pef`, which stores full maxima (512 MB at 64/1). This task measures the honest version, with
full superblock maxima, so that it is comparable with `pef` and with SIMDBP.

1. Question: with full superblock maxima stored, does replacing each posting's 8-bit value by "low half + flag +
   replacement high half where needed" make the index smaller than `pef`, and at which superblock sizes?
2. Hypothesis and mechanism: positions and the superblock level are identical to `pef`, so only the cost of a
   value changes: 8 bits in `pef` versus 4 + 1 + 4 x (correction rate) here. BS1_1 measured correction rates of
   61 % / 70 % / 77 % at 32 / 64 / 128 (a posting's high half usually differs from its superblock maximum's,
   because most postings are well below the maximum). That gives 7.44 / 7.80 / 8.10 bits per value: a small win at
   32, a smaller one at 64, and a LOSS at 128, where bigger superblocks have higher maxima and more corrections.
3. Prediction (bytes; block level = BS1_1 model block bytes + 229,104 B of row headers; superblock level = pef's
   measured superblock bytes exactly; bits per posting = total x 8 / 1,500,950,638):
   | geometry | blocks | superblocks (exact) | total | bits/posting | vs pef |
   |---|---:|---:|---:|---:|---:|
   | 32/1 | 2.5351 GB | 704,174,661 | 3.239 GB (3.235-3.245) | 17.27 | -105 MB (-3.2 %) |
   | 64/1 | 2.6021 GB | 511,781,487 | 3.114 GB (3.110-3.120) | 16.60 | -38 MB (-1.2 %) |
   | 128/1 | 2.6588 GB | 361,959,915 | 3.021 GB (3.017-3.027) | 16.10 | +18 MB (+0.6 %) |
   Arithmetic for 64/1: positions 2,640,424,361 - 1,500,950,638 = 1,139.47 MB; low halves 1,500.95/2 = 750.48 MB;
   flags 1,500.95/8 = 187.62 MB; corrections 1,049.08/2 = 524.54 MB (plus per-term rounding);
   sum 2,602.1 MB; plus 511.78 MB = 3,113.9 MB. Against SIMDBP at 64/1 (BS1_1 model, 37.488 GB): 0.083 x.
   Round trip yes on every term at all three geometries.
4. What changes: one new format only. Fixed: the frozen benchmark, the CIFF, the interface, `pef` and every other
   format, the PEF partitioning.
5. Measurement: the benchmark's results.tsv rows (total_bytes, blocks=, superblocks=, bits_per_posting, round
   trip, wall_s). Baselines: `pef` rows of 20261215-06 (measured), SIMDBP (BS1_1 model, labelled as such).
   decode_proxy_ns is NA: size and correctness only. The report must also give, from the summary JSON or a unit
   test on a few terms, the number of flagged postings if the benchmark output does not show it.
6. Success: all rows round-trip "yes", superblocks= equals pef's value exactly at each geometry, totals within
   the predicted ranges. Failure that teaches: a total near 2.88 GB at 64/1 means something is not stored (check
   superblock bytes first); a total more than 0.5 % above prediction means extra per-term overhead (report which
   stream). Stop: if the job fails or a round trip is "no", do not retry tonight; report and move on.
7. Run time: `pef` took 128.6 s of benchmark wall time (3 min job). This format does a little more work per term
   (decoding superblocks before blocks, bit unpacking), so expect about 5 min; plan 10 min, hard limit 30 min.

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
