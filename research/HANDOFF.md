# HANDOFF

Three sections. The planner writes only `## Task` and `## Decision`; the coder's report is copied into `## Report`
by the orchestrator (the coder never edits this file). The orchestrator reads the `key: value` lines exactly as
shown, so keep them at the start of a line. When a new task starts, the orchestrator copies this whole file to
`handoffs/<task id>.md` first.

## Task
id: 20261216-02
expected_minutes: 8
hard_limit_minutes: 24
geometry: 32/1,64/1,128/1

Format to register: `t56_bitmap` (new file `src/bs1/formats/t56_bitmap.rs`, plus `pub mod t56_bitmap;` and an `ALL`
entry in `src/bs1/formats/mod.rs`). Job: `JOB_CMD="bs1_bench --format t56_bitmap --sb 32,64,128"`, `EXPECTED_MIN=8`.

Plain description. Parker's dense/sparse hybrid group layout (the 128/8 best, "T56"), with a directory that lists
only occupied groups. Each level of a term is seen as a row of values (document level: one value per document,
`docs` values; superblock level: one maximum per superblock, ceil(docs / sb) values), cut into groups of 256
consecutive values. A group with no nonzero value stores nothing. An occupied group is stored either as
(position in group, value) byte pairs, if it has at most 56 nonzeros AND 2 x count < 32 x width bytes, or else
bit-packed with the SIMDBP 256-value kernel at the width (bits) of its largest value, which costs exactly 32 x width
bytes. A bitmap (one bit per group, all groups of the row) says which groups are occupied, with a rank sample so an
occupied group's index among occupied groups is found with at most 8 word popcounts; then a per-group 16-bit offset
(plus a 32-bit base every 32 occupied groups) gives where its payload starts. Method family 4 (group layouts with a
compact directory), step back 2026-12-16 "Next tasks" item (1), followed as written: no result since gives a reason
to deviate (20261216-01 was the stack's last refinement, which is why the step back moved to other families).
This is the only family whose read path stays close to Parker's: locating any document's group costs one bitmap
word, one rank sample and a few popcounts, with no decoding of earlier postings. So its size is the size price of a
cheap read path at block size 1, which is the number the PEF stack must be compared against once speed is measured.

Layout of each level's byte vector (same layout for `blocks` and `superblocks`, the latter built from
`superblock_maxima(postings, sb)` placed at their superblock indices). Copy the rules of
`examples/bs1/sparse_directory.rs` (`Bitmap`, `CompactPayload::append`, `record`) so the bytes match the BS1_2 model:
- 16-byte row header: u32 row length in values, u32 occupied group count, u32 payload length in bytes, u32 zero.
- bitmap: ceil(groups / 64) u64 words, bit g set when group g is occupied (groups = ceil(row length / 256)); then
  one u32 prefix count (occupied groups before this span) per 8 words. Omitted entirely when the row is empty.
- per occupied group: u32 base every 32 occupied groups (payload offset in u16 words of the first group of the
  32), one u16 offset relative to that base, one u8 kind: 1..8 = dense at that width, 9..64 = 8 + number of pairs.
- payload: groups in order; pairs as (position mod 256 as u8, value as u8); dense groups packed exactly as
  `CompactPayload::append` does (`Kernel::best(16).pack(16, width, ...)` over 256 values, 32 x width bytes).
- 32-byte zero tail (SIMD over-read padding, as in Parker's rows).
- Decoding must locate every occupied group through the directory (bitmap test, rank sample plus popcounts, base
  plus offset, kind), not by walking the payload in order, so the full-data round trip proves the directory bytes.

1. Question: with real stored bytes and a full round trip, how big is the hybrid group layout with an
   occupied-groups-only bitmap directory at 32/1, 64/1 and 128/1, and does it equal the BS1_2 size model?
2. Hypothesis and mechanism: the BS1_2 model (checkpoints/BS1_2.md, examples/bs1/sparse_directory.rs) computed these
   bytes from the same rules, so the totals should match it to the byte, as the measured `simdbp` row matched its
   model (20261215-08). Unlike `simdbp`, the model was never round-tripped through stored bytes on all terms, and
   one earlier BS1_1 model omitted bytes (sb_high_nibble), so a match is not a formality. Why it stays far above the
   PEF stack: at block size 1 only 18.25 % of document groups are occupied, with on average
   1,500,950,638 / 180,515,446 = 8.3 postings each. A pair costs 2 bytes = 16 bits per posting, a dense group 32 x
   width bytes; the model's payload is 3,078,252,982 x 8 / 1,500,950,638 = 16.4 bits per posting, against
   6.07 + 7.14 = 13.2 bits for positions plus values in pef_vpack32_sbd_res. The directory adds 515.2 MB (bitmap and
   rank samples about 131.5 MB, offsets 383.6 MB) plus 180.5 MB of kinds, i.e. about 3.7 bits per posting more.
   The superblock level is a dense-ish row (61 / 70 / 78 % of groups occupied), so it is close to dense SIMDBP.
3. Prediction (written before the run), exact if the layout equals the model:
   - blocks = 3,775,299,860 B at every geometry (payload 3,078,252,982 + directory 515,156,808 + kinds and row
     headers 180,973,654 + tail 916,416).
   - superblocks = 1,034,521,449 / 753,685,595 / 529,509,741 B at 32 / 64 / 128.
   - totals = 4,809,821,309 / 4,528,985,455 / 4,304,809,601 B, i.e. 0.123 / 0.121 / 0.118 x dense SIMDBP (measured
     39.190 / 37.488 / 36.440 GB), +1,465 / +1,377 / +1,302 MB vs pef, and +1,915 / +1,715 / +1,556 MB vs the
     current smallest (pef_vpack32_sbd_res).
   - Allowed deviation: header or tail contents may differ in meaning but not in size; any total that differs from
     the model by more than 1 MB must be explained (which component) in the report.
4. What changes: a new format with a different family of layout (groups of 256 slots instead of a posting list);
   it is compared as a whole, not as one change to the PEF stack. Fixed: the T56 rule (56 pairs, strictly smaller
   than dense), group size 256, the SIMDBP 256 kernel, the directory rules of BS1_2 (bitmap, rank sample per 8
   words, u32 base per 32 occupied groups, u16 offset, u8 kind), the benchmark, the CIFF, the interface, every other
   format. Do not tune anything (threshold, group size, directory) in this task: variants come later, one at a time.
5. Measurement: the benchmark's results.tsv rows (total_bytes, blocks=, superblocks=, bits_per_posting, round trip,
   wall_s). Compared against the model numbers above, dense `simdbp` (20261215-08, the ratio for Parker), `pef`
   (20261215-06) and the current smallest `pef_vpack32_sbd_res` (20261216-01). decode_proxy_ns is NA: size and
   correctness only. In the report, give the component split for the 64/1 rows if the coder can compute it cheaply
   in a unit test or from the summary JSON (payload, bitmap plus rank, offsets, kinds, headers plus tail, number of
   sparse and dense groups); otherwise say it is not available.
6. Success: all rows round-trip "yes", decoding goes through the directory, totals equal the model (within 1 MB,
   any gap explained). The result is useful whatever it shows: a match turns family 4's size from a model into a
   measured, provisional number and fixes "the size price of an O(1)-locate layout" at about +1.7 GB over the
   smallest PEF-stack row at 64/1. Failure that teaches: a total more than 1 MB below the model means bytes are
   missing (check the directory and tail first); more than 1 MB above means the model missed bytes, which would also
   change the T56 + fdir numbers in program.md. Stop: if the job fails, times out, or a round trip is "no", do not
   retry tonight; report.
7. Run time: the BS1_2 offline scan (same rules, size only) took 50 s; dense `simdbp` in bs1_bench took 273.8 s and
   the PEF formats 129-182 s. This format decodes only occupied groups, so plan 8 min, hard limit 24 min. Memory
   under 100 MB RSS.

Unit tests the coder adds (in the format file): empty row (no postings: only header and tail, bitmap omitted); one
posting at doc 0 and one at doc docs - 1 with docs not a multiple of 256 (last partial group); threshold cases:
width-8 groups with 56 postings (pairs) and 57 (dense); width-1 groups with 15 postings (30 < 32 bytes, pairs) and
16 (32 is not < 32, dense); occupied groups 511, 512, 513 (rank-sample boundary at word 8) and more than 32 occupied
groups (base boundary at occupied group 32 and 33); every group occupied at width 8 (largest relative offset);
random terms at sb 32, 64, 128; byte length equals an independent formula (16 + 8 x ceil(groups/64) + 4 x
ceil(words/8) + 4 x ceil(occ/32) + 2 x occ + occ + payload + 32, bitmap terms 0 when empty); flipping one set bitmap
bit (and only that) changes the decoded postings (shows decoding reads the directory). Superblock level uses the
same tests on `superblock_maxima`.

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
id: 20261216-01
decision: KEEP
reason: gate PASS, job rc 0, all rows round-trip yes; -2.30 / -1.47 / -0.68 % vs pef_vpack32_sbd (about half the predicted gain), new smallest in size only, read cost unmeasured
claim: provisional
