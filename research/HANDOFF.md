# HANDOFF

Three sections. The planner writes only `## Task` and `## Decision`; the coder's report is copied into `## Report`
by the orchestrator (the coder never edits this file). The orchestrator reads the `key: value` lines exactly as
shown, so keep them at the start of a line. When a new task starts, the orchestrator copies this whole file to
`handoffs/<task id>.md` first.

## Task
id: 20261215-10
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format to register: `pef_vpack32_sbd` (new file `src/bs1/formats/pef_vpack32_sbd.rs`, plus
`pub mod pef_vpack32_sbd;` and an `ALL` entry in `src/bs1/formats/mod.rs`). Job:
`JOB_CMD="bs1_bench --format pef_vpack32_sbd --sb 32,64,128"`, `EXPECTED_MIN=10`.

Plain description. Same as `pef_vpack32` (the current smallest format), except that the superblock level no longer
stores WHICH superblocks are occupied. A superblock is occupied exactly when the term has a posting in it, so the
list of occupied superblocks is the list of distinct values doc / sb over the term's document positions, which the
block level already stores. The superblock level keeps only the maxima, in superblock order, packed exactly as
`pef_vpack32` packs values (32-value chunks, a 4-bit width per chunk, two widths per byte low nibble first, then the
payload least-significant bit first). The decoder of the superblock level first decodes the document positions from
`enc.blocks` (allowed: everything needed is inside the two byte vectors), derives the occupied superblock indices,
then reads that many maxima from `enc.superblocks`. Method family 7 (position sharing between levels), our idea;
step back 2026-12-15 "Next tasks" item (2). Built on `pef_vpack32` rather than `pef` so that it changes one thing
relative to the current best and its result is directly a candidate for "best per geometry".

Layout:
- `blocks`: byte-identical to `pef_vpack32`'s `blocks` (reuse its code; factor shared helpers out if needed,
  without changing `pef_vpack32`'s bytes or behaviour).
- `superblocks`: ceil(m / 32) width nibbles, rounded up to a whole byte, then the packed payload of the m maxima.
  Nothing else: no posting count, no positions, no PEF header. m is derived from the block level. An empty term
  (m = 0) has an empty `superblocks` vector.
- `decode_blocks` must not need `superblocks`.

1. Question: how many bytes does the superblock level save when its positions are derived from the block level
   instead of stored, at 32/1, 64/1 and 128/1?
2. Hypothesis and mechanism: storing superblock positions is pure redundancy at block size 1, because the occupied
   superblocks are a function of the document positions. In `pef` the superblock level is a second PEF list
   (positions plus headers) plus one byte per occupied superblock; removing the PEF part leaves only the maxima.
   The number of occupied superblocks m is known exactly from the `pairs` model rows (exactly 5 bytes per entry,
   results/bs1/totals.tsv): m = 462,324,076 / 347,872,002 / 254,622,657 at 32 / 64 / 128. So pef's superblock
   positions part = pef superblocks - m = 704,174,661 - 462,324,076 = 241,850,585 B (32), 511,781,487 - 347,872,002
   = 163,909,485 B (64), 361,959,915 - 254,622,657 = 107,337,258 B (128). The maxima section is unchanged from
   `pef_vpack32`, so the saving equals exactly that positions part.
3. Prediction (written before the run; exact arithmetic, so a miss means a byte-accounting error or a wrong m):
   - blocks = 2,520,359,237 B at all three geometries (identical to pef_vpack32).
   - superblocks = pef_vpack32 superblocks - positions part: 684,524,541 - 241,850,585 = 442,673,956 B (32/1);
     499,572,290 - 163,909,485 = 335,662,805 B (64/1); 354,869,013 - 107,337,258 = 247,531,755 B (128/1).
     That is 7.66 / 7.72 / 7.78 bits per superblock maximum.
   - totals: 2,963,033,193 B (32/1), 2,856,022,042 B (64/1), 2,767,890,992 B (128/1).
     vs pef_vpack32: -241.9 / -163.9 / -107.3 MB (-7.5 / -5.4 / -3.7 %). vs pef: -381.6 / -296.2 / -234.5 MB.
     vs dense SIMDBP (measured): 2.963 / 39.190 = 0.0756 x, 2.856 / 37.488 = 0.0762 x, 2.768 / 36.440 = 0.0760 x.
   - Tolerance: within 0.1 MB of each predicted total; beyond that, explain the difference before anything else.
4. What changes: only the superblock level drops its stored positions (PEF list and its headers). Fixed: the block
   level bytes, the value packing rule, the benchmark, the CIFF, the interface, every other format.
5. Measurement: the benchmark's results.tsv rows (total_bytes, blocks=, superblocks=, bits_per_posting, round trip,
   wall_s). Baselines: `pef_vpack32` (20261215-09, the current best, same blocks), `pef` (20261215-06), dense
   `simdbp` (20261215-08) for the ratio given to Parker. decode_proxy_ns is NA: size and correctness only. Known
   read-cost risk to state in the report, not to measure: finding the maximum of superblock j needs the rank of j
   among occupied superblocks, which now requires walking the block-level positions; search reads superblock
   bounds for every query term, so this may be far more expensive than reading a separate list. The size number is
   therefore an upper bound on what position sharing can save, not a usable layout yet.
6. Success: all rows round-trip "yes"; blocks= equals 2,520,359,237 at all three geometries; totals within 0.1 MB of
   the prediction. Failure that teaches: superblocks= larger than predicted means the maxima section is not packed
   like pef_vpack32's or some header remains; smaller means bytes are missing (check that the round trip compares
   superblocks decoded from the stored bytes and that nothing is passed outside the two vectors). Stop: if the job
   fails, times out, or a round trip is "no", do not retry tonight; report.
7. Run time: pef_vpack32 took 129.6 s for three geometries; superblock decoding now also decodes the block
   positions once more per term, about +30-60 s. Plan 10 min, hard limit 30 min. Memory: under 100 MB RSS.

Unit tests the coder adds (in the format file): empty term; one posting; all postings in one superblock; postings
in the first and last superblock (doc 0 and doc docs - 1, docs not a multiple of sb); m = 31, 32, 33 occupied
superblocks (partial last chunk); random terms at sb 32, 64, 128; `blocks` byte-identical to `pef_vpack32`'s for the
same term; `superblocks` length equals `pef_vpack32`'s superblocks length minus its positions prefix length.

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
