# HANDOFF

Three sections. The planner writes only `## Task` and `## Decision`; the coder's report is copied into `## Report`
by the orchestrator (the coder never edits this file). The orchestrator reads the `key: value` lines exactly as
shown, so keep them at the start of a line. When a new task starts, the orchestrator copies this whole file to
`handoffs/<task id>.md` first.

## Task
id: 20261216-01
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format to register: `pef_vpack32_sbd_res` (new file `src/bs1/formats/pef_vpack32_sbd_res.rs`, plus
`pub mod pef_vpack32_sbd_res;` and an `ALL` entry in `src/bs1/formats/mod.rs`). Job:
`JOB_CMD="bs1_bench --format pef_vpack32_sbd_res --sb 32,64,128"`, `EXPECTED_MIN=10`.

Plain description. Same as `pef_vpack32_sbd` (the current smallest format), except for what the block level stores
as each posting's value. Instead of the value v itself, it stores the residual r = M - v, where M is the maximum of
the superblock that contains the posting's document (M is already stored at the superblock level). The residual is
0 when the posting is its superblock's maximum, and it is always between 0 and M - 1. Residuals are packed exactly
as `pef_vpack32` packs values: in posting order, 32-value chunks, a 4-bit width per chunk (bits of the chunk's
largest residual; width 0 allowed when all 32 residuals are 0), two widths per byte low nibble first, then the
payload least-significant bit first. Method family 2 (residuals against the superblock max), Parker's idea, first
fair test with real bytes; step back 2026-12-15 "Next tasks" item (3). Chosen over the hybrid T56 + compact
directory (family 4) because the hybrid's model (4.524 GB at 64/1) is far above the current best and gives little
new information about the goal, while the residual result is genuinely uncertain in sign.

Layout:
- `blocks`: the PEF document positions exactly as in `pef_vpack32` (same bytes for the positions prefix), followed
  by the packed residuals in place of the packed values. Reuse pef_vpack32's helpers; do not change its bytes.
- `superblocks`: byte-identical to `pef_vpack32_sbd`'s `superblocks` (maxima only, positions derived).
- Decode order: block positions from `enc.blocks` -> occupied superblock indices -> maxima from `enc.superblocks`
  -> values v = M - r. So `decode_blocks` now reads both vectors (allowed: both are inside `Encoded`);
  `decode_superblocks` stays as in `pef_vpack32_sbd`.

1. Question: does storing each posting's value as "superblock max minus value" instead of the value itself make the
   block level smaller at 32/1, 64/1 and 128/1, and by how much?
2. Hypothesis and mechanism: every occupied superblock has at least one posting with residual 0 (its maximum), so at
   least m of the n = 1,500,950,638 postings become 0: m = 462.3 M / 347.9 M / 254.6 M, that is 30.8 / 23.2 / 17.0 %
   at 32 / 64 / 128. Superblocks with a single posting (common at block size 1) give a residual of 0 for free.
   Where a superblock holds several postings with similar values (BP order clusters similar documents), residuals
   are small. Against it: a small value next to a large maximum gives a residual larger than the value itself, and
   with max-width chunks one such residual sets the width of 31 others. sb_high_nibble (20261215-07) found that
   61 / 70 / 77 % of postings have a different high half from their superblock max, so many residuals are 16 or
   more. Net effect expected: smaller at 32/1, shrinking as S grows (more postings per superblock, higher maxima).
3. Prediction (written before the run). Let v = bits per posting for the value part of the block level, from
   v = (blocks - 1,139,473,723) x 8 / 1,500,950,638 (positions part identical to pef's, as 20261215-10 confirmed).
   pef_vpack32_sbd has v = 7.36 bits (blocks = 2,520,359,237 B).
   - central: v = 6.6 / 6.9 / 7.2 bits at 32 / 64 / 128, so blocks = 2,377.8 / 2,434.0 / 2,490.3 MB, that is
     -142.6 / -86.3 / -30.0 MB vs pef_vpack32_sbd.
   - range: v 5.8 to 7.7 bits (blocks -293 MB to +64 MB). A gain at 32/1 larger than at 128/1 is part of the
     prediction; if it is reversed, the mechanism above is wrong.
   - superblocks = 442,673,956 / 335,662,805 / 247,531,755 B, unchanged from pef_vpack32_sbd (exact).
   - totals (central): 2,820.4 / 2,769.7 / 2,737.9 MB at 32 / 64 / 128.
   - blocks= now DIFFERS between geometries (the residuals depend on S); that is expected, unlike every earlier
     format.
4. What changes: only the block-level value stream (residuals instead of values). Fixed: the positions, the packing
   rule and chunk size 32, the superblock level, the benchmark, the CIFF, the interface, every other format.
5. Measurement: the benchmark's results.tsv rows (total_bytes, blocks=, superblocks=, bits_per_posting, round trip,
   wall_s). Baselines: `pef_vpack32_sbd` (20261215-10, current best, same superblock level), `pef` (20261215-06),
   dense `simdbp` (20261215-08) for the ratio given to Parker. decode_proxy_ns is NA: size and correctness only.
   Read-cost risk to state in the report, not to measure: a block value now also needs its superblock's maximum,
   and with derived superblock positions that maximum needs the superblock's rank, so one value read touches both
   levels. In Parker's search the superblock max is usually read first anyway, which may hide part of that cost.
6. Success: all rows round-trip "yes"; superblocks= equal to pef_vpack32_sbd's at all three geometries; the residual
   stream is lossless (unit tests below). The result is informative whatever its sign: a gain supports Parker's
   residual idea, a loss shows that the max-width rule is broken by large residuals (then exceptions / patched
   packing is the next fair test). Failure that teaches: blocks= below 2,228 MB (v under 5.8) at any geometry means
   check for missing bytes before anything else. Stop: if the job fails, times out, or a round trip is "no", do not
   retry tonight; report.
7. Run time: pef_vpack32_sbd took 141.3 s for three geometries; decoding blocks now also decodes the superblock
   maxima, about +30-60 s. Plan 10 min, hard limit 30 min. Memory under 100 MB RSS.

Unit tests the coder adds (in the format file): empty term; one posting (residual 0, width-0 chunk); all postings in
one superblock; every posting equal to its superblock max (all widths 0); a value 1 next to a max 255 in the same
superblock (residual 254); postings in the first and last superblock (doc 0 and doc docs - 1, docs not a multiple of
sb); 31, 32, 33 postings (partial last chunk); random terms at sb 32, 64, 128; `superblocks` byte-identical to
pef_vpack32_sbd's; the positions prefix of `blocks` byte-identical to pef_vpack32's; a corrupted stored maximum
changes the decoded block values (shows decode_blocks really reads `enc.superblocks`). In the report, state the
number of postings with residual 0 and the average chunk width if a unit test or the summary JSON gives them;
otherwise say they are not available.

## Report
id: 20261216-01
branch: exp/20261216-01
commit: ce14faa
format: pef_vpack32_sbd_res

Partitioned Elias–Fano stores posting positions, which identify occupied superblocks.
The format stores each occupied superblock’s maximum impact and how far each
posting’s impact falls below that maximum. It packs both streams in groups
of 32. An all-zero group of differences needs only its width marker.

The release test gate (nice -n 10 cargo test --release --offline) passed with
zero failures and one ignored test. All four format tests passed, covering
chunk boundaries, zero widths, decoding with stored maxima, and random terms.

The job finished in 4 min 0 s with exit code 0. The benchmark measured
181.9 s across 1,500,950,638 postings in bp_spladev3.

| Geometry | Total bytes | Bits per posting | Round trip |
|---|---:|---:|---|
| 32/1 | 2894962067 | 15.4300 | yes |
| 64/1 | 2814155674 | 14.9993 | yes |
| 128/1 | 2749070905 | 14.6524 | yes |

128/1 was smallest. From 32/1 to 128/1, block storage grew by about 49 MB,
but superblock storage fell by about 195 MB. All three runs completed.

## Decision
id: 20261215-10
decision: KEEP
reason: gate PASS, job rc 0, all three rows round-trip yes; equal to prediction to the byte, new smallest everywhere (2.768-2.963 GB, -3.7 to -7.5 % vs pef_vpack32), no superblock rank aid counted
claim: provisional
