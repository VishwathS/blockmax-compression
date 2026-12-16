# HANDOFF

Three sections. The planner writes only `## Task` and `## Decision`; the coder's report is copied into `## Report`
by the orchestrator (the coder never edits this file). The orchestrator reads the `key: value` lines exactly as
shown, so keep them at the start of a line. When a new task starts, the orchestrator copies this whole file to
`handoffs/<task id>.md` first.

## Task
id: 20261215-06
expected_minutes: 20
hard_limit_minutes: 60
geometry: 32/1,64/1,128/1

Format to run: `pef` (the EXISTING reference format in `src/bs1/formats/pef.rs`). No new format this task.

Why no new format: program.md names this as the first task of the first real night. results.tsv is empty, so
every later format would have nothing measured by the frozen benchmark to be compared against. This task creates
the reference rows. Partitioned Elias-Fano (PEF) means: each term's document numbers are split into partitions,
each partition stores its numbers with Elias-Fano coding (high bits in unary buckets, low bits packed), and each
value is stored as one plain byte. Paper: Ottaviano and Venturini 2014.

1. Question: does the PEF size model from BS1_1 hold when real bytes are stored and every term is round-tripped
   by the frozen benchmark, at 32/1, 64/1 and 128/1?
2. Hypothesis and mechanism: yes, within 0.5 %. The model already counted positions and values exactly; the only
   known difference is the serialized row header (12 bytes instead of 4), which adds about
   8 bytes x 28,638 terms x 2 levels = 0.46 MB, under 0.02 % of 3 GB. A larger gap would mean the model or the
   format mis-counts something (partition metadata, level framing, or superblock positions).
3. Prediction (both levels, term dictionary excluded; bits per posting = total bytes x 8 / 1,500,950,638):
   | geometry | predicted total bytes | predicted bits per posting |
   |---|---:|---:|
   | 32/1 | 3.344 GB (3.33-3.36) | 17.8 |
   | 64/1 | 3.152 GB (3.14-3.17) | 16.8 |
   | 128/1 | 3.002 GB (2.99-3.02) | 16.0 |
   Round trip: yes on all terms at all three geometries. Against SIMDBP at 64/1 (37.488 GB): about 0.084 x.
4. What changes: nothing in the code. The coder only writes `.orch/20261215-06/job.env`:
   `JOB_CMD="bs1_bench --format pef --sb 32,64,128"` and `EXPECTED_MIN=20`, and confirms
   `nice -n 10 cargo test --release --offline` passes. Optional: extra unit tests for `pef` edge cases (a term
   with one posting, a term whose postings fill a whole superblock, the last document id 8,841,822), with no change
   to `pef`'s behaviour or bytes. What stays fixed: the frozen benchmark, the CIFF, the interface, every format.
5. Measurement: the benchmark's own results.tsv rows (total_bytes, bits_per_posting, roundtrip_all_terms, wall_s
   in notes). Compared against the BS1_1 model numbers above and against SIMDBP (BS1_1 model: 37.488 GB at 64/1).
   decode_proxy_ns is NA: size and correctness only.
6. Success: three rows, round trip "yes" on all, each total within 0.5 % of its prediction. Failure: any round
   trip "no", or any total off by more than 0.5 % (then the report must say which level, block or superblock,
   carries the gap; the summary JSON gives per-level bytes). Stop: if the job fails, do not retry tonight; the next
   task proceeds with the BS1_1 model numbers as provisional references.
7. Run time: one streaming pass encodes all three geometries; plan 20 min (15 min guide for one format plus
   extra encoding for two more superblock sizes). Hard limit 60 min. Record wall_s to calibrate later tasks.

## Report
id: 20261215-06
branch: exp/20261215-06
commit: f2c9793
format: pef

PEF stores document positions and their values in one list and nonempty superblock positions and their maximum values in another. Both lists compress positions with Partitioned Elias-Fano and store each value in one byte.

The release test gate (`cargo test --release --offline`) passed with 200 tests passed, 0 failed and 1 ignored.
The job completed with exit code 0 in 3 min 0 s. The benchmark itself took 128.6 s on bp_spladev3.

| Geometry | Total bytes | Bits per posting | Round trip |
|---|---:|---:|---|
| 32/1 | 3344599022 | 17.8266 | yes |
| 64/1 | 3152205848 | 16.8011 | yes |
| 128/1 | 3002384276 | 16.0026 | yes |

128/1 was smallest. All savings came from the superblock list. The block list stayed at 2640424361 bytes across all three geometries. No unfinished work was identified.

## Decision
id: 20261215-06
decision: KEEP
reason: gate PASS, job rc 0, all three rows round-trip yes; bytes equal the BS1_1 model plus 8 B per term per level as predicted
claim: provisional
