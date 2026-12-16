# HANDOFF

Three sections. The planner writes only `## Task` and `## Decision`; the coder's report is copied into `## Report`
by the orchestrator (the coder never edits this file). The orchestrator reads the `key: value` lines exactly as
shown, so keep them at the start of a line. When a new task starts, the orchestrator copies this whole file to
`handoffs/<task id>.md` first.

## Task
id: 20261215-09
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format to register: `pef_vpack32` (new file `src/bs1/formats/pef_vpack32.rs`, plus `pub mod pef_vpack32;` and an
`ALL` entry in `src/bs1/formats/mod.rs`). Job: `JOB_CMD="bs1_bench --format pef_vpack32 --sb 32,64,128"`,
`EXPECTED_MIN=10`.

Plain description. Same as the reference `pef` (document positions in Partitioned Elias-Fano, superblock positions
in a second Partitioned Elias-Fano list), but the values are no longer one raw byte each. Instead the term's values,
in posting order, are cut into chunks of 32 values; each chunk stores its width w (the number of bits of its
largest value, 1..8) in a 4-bit nibble, and then its 32 values packed at w bits each (32 x w bits = 4w bytes, so
every full chunk ends on a byte; only the last, partial chunk is rounded up to a whole byte). Applied to both
levels: posting values at the document level, superblock maxima at the superblock level. Idea: plain bit-packing
of values (frame of reference / binary packing, the standard posting-list technique, e.g. Lemire & Boytsov 2015;
same group rule as Parker's SIMDBP but over postings instead of documents). It is family 1 ("values bit-packed")
and the fair baseline asked for by challenge 4 of 20261215-07: does the superblock-prediction trick of
`sb_high_nibble` beat simple packing at all?

Layout of each level's byte vector:
- The exact bytes `PartitionedEf::positions_to_bytes` writes today (the pef prefix including the posting count,
  without values). Reuse it and `positions_from_bytes`; do not change `src/lab/pef.rs` behaviour.
- Then ceil(n / 32) width nibbles, two per byte (low nibble first), rounded up to a whole byte.
- Then the packed payload, chunk after chunk, values least-significant bit first within the chunk (any fixed,
  documented bit order is fine; scalar code is fine, no SIMD needed).
- Nothing else. n comes from the positions prefix.
So `blocks` = pef's block bytes minus n value bytes plus nibbles plus packed payload; the coder should state this
identity in the report and a unit test should check that the positions prefix is byte-identical to pef's.

1. Question: if each run of 32 consecutive values (in posting order) is packed at the width of its largest value,
   how many bits per value does that cost at both levels, compared with pef's 8 raw bits and with
   `sb_high_nibble`'s 7.44 / 7.80 / 8.10 bits at 32/1 / 64/1 / 128/1?
2. Hypothesis and mechanism: values are 1..255 but small values dominate. From the global value histogram
   (results/bs1/study.tsv, `value` lines): about 77 % of postings are below 64 (6 bits), about 19 % are 64-127 and
   about 4 % are 128 or above. If values were independent of each other, almost every 32-value chunk would hold one
   value of 64 or more (0.77^32 is about 0.02 %), and about 73 % of chunks one value of 128 or more
   (1 - 0.96^32), so the width would be about 7.7 bits plus 0.125 bits of nibble: almost no gain. Packing wins only
   because values are NOT independent: each term has its own scale (stop-word-like terms have low impacts), and BP
   ordering puts similar documents next to each other, so neighbouring values tend to be similar. This task
   measures how strong that local correlation is. Superblock maxima are larger values, so they gain less.
3. Prediction (written before the run). Document level: pef positions are fixed at 1,139,473,723 B (20261215-07
   arithmetic); values cost v bits per posting including the nibble. Central v = 7.2, range 6.6 to 7.9:
   - blocks = 1,139,473,723 + 1,500,950,638 x v / 8 = 2,490 MB central (range 2,378 to 2,622 MB), vs pef
     2,640.4 MB: -150 MB central (range -262 to -19 MB). Same at all three geometries.
   - superblocks: within -20 MB to +5 MB of pef's (704.2 / 511.8 / 362.0 MB), central -8 MB at 64/1.
   - 64/1 total: about 3,152 - 150 - 8 = 2,994 MB central (range 2,870 to 3,138 MB), i.e. 0.080 x dense SIMDBP
     (37,488 MB) and -5 % vs pef; vs sb_high_nibble (3,114 MB) about -120 MB.
   If v is at or below 7.44 / 7.80 bits, simple packing beats the superblock prediction of sb_high_nibble at
   32/1 / 64/1 and that prediction adds nothing on its own.
4. What changes: only how values are stored (raw bytes -> 32-value chunks at their max width). Fixed: pef's
   positions and partitioning, the benchmark, the CIFF, the interface, every other format.
5. Measurement: the benchmark's results.tsv rows (total_bytes, blocks=, superblocks=, bits_per_posting, round trip,
   wall_s). Baselines: `pef` rows (20261215-06) for the effect of value packing, `sb_high_nibble` rows
   (20261215-07) for the comparison asked above, dense `simdbp` rows (20261215-08) for the ratio given to Parker.
   Derived value cost (estimated by subtraction, exact if the positions prefix is identical to pef's):
   v = (blocks - 1,139,473,723) x 8 / 1,500,950,638. decode_proxy_ns is NA: size and correctness only.
   No extra counts are required; do not add instrumentation to the frozen bench.
6. Success: all rows round-trip "yes"; blocks= identical at all three geometries; v between 6.0 and 7.9 bits.
   Failure that teaches: v >= 7.9 bits means local correlation is too weak for max-width chunks and the next value
   test should be exceptions (patched packing, OptPFD style) or entropy coding, not plain packing; v < 6.0 would
   be suspicious (check that values are really stored, the nibble array is counted, and the round trip compares
   values, not only positions). Stop: if the job fails, times out, or a round trip is "no", do not retry tonight;
   report.
7. Run time: `pef` took 128.6 s and `sb_high_nibble` 157.5 s for three geometries; packing adds a cheap scalar
   pass over 1.5 G values per geometry at encode and decode, so about 3-5 min. Plan 10 min, hard limit 30 min.
   Memory: under 100 MB RSS.

Unit tests the coder adds (in the format file): empty term; one posting; n = 31, 32, 33, 64, 65 (partial last
chunk); a chunk whose max is 255 (width 8) and one whose max is 1 (width 1); random terms at sb 32, 64, 128; the
positions prefix equals pef's bytes for the same term.

## Report
id: 20261215-09
branch: exp/20261215-09
commit: 01eebe4
format: pef_vpack32

Both the posting list and the superblock maxima use partitioned Elias–Fano
to store positions. Each group of up to 32 values uses the bit width needed
by its largest value, with a minimum of one bit. Two widths fit in one byte.

The release test gate passed (`nice -n 10 cargo test --release --offline`).
Format tests covered chunk boundaries, width order, and comparisons of
encoded positions against PEF on random terms.

The job finished with exit code 0 in 3 min 0 s. The benchmark itself took
129.6 s for all 28,638 terms in bp_spladev3.

| Geometry | Total bytes | Bits per posting | Round trip |
|---|---:|---:|---|
| 32/1 | 3204883778 | 17.0819 | yes |
| 64/1 | 3019931527 | 16.0961 | yes |
| 128/1 | 2875228250 | 15.3248 | yes |

128/1 was smallest. All savings came from the superblock data, as the
block data stayed at 2520359237 bytes across all three runs. No open issues.

## Decision
id: 20261215-09
decision: KEEP
reason: gate PASS, job rc 0, all three rows round-trip yes; new smallest at every geometry (2.875-3.205 GB, -4.2 % vs pef, v = 7.36 bits), no offset directory counted
claim: provisional
