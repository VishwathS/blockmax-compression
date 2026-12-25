# HANDOFF

Three sections, written by the orchestrator (orch/run_night.sh) and the planner. `## Queue` holds up to
3 task blocks, each headed `### Task <id>`, written by the planner in one task turn and run in order by the
coder. The coder's reports are copied into `## Reports` (`### Report <id>`) by the orchestrator. In one review turn
the planner writes one `### Decision <id>` block per reviewed task into `## Decisions`. The orchestrator reads the
`key: value` lines exactly as shown, so keep them at the start of a line. Before a new queue is written, the
orchestrator copies this whole file to `handoffs/<id>.md` for every task of the old queue.

## Queue

### Task 20261224-03
id: 20261224-03
expected_minutes: 6
hard_limit_minutes: 18
geometry: 32/1,64/1,128/1

Format name to register: `bic_pfor32_sbd_res_dir` (file `src/bs1/formats/bic_pfor32_sbd_res_dir.rs`).
Benchmark: `bs1_bench --format bic_pfor32_sbd_res_dir --sb 32,64,128`.

1. Question. What does the smallest layout so far (`bic_pfor32_sbd_res`) cost once it also stores a directory that
   lets a reader fetch one superblock (its maximum and all its block values) without decoding the whole term?
   This is item 1 of Vishwath's queue in program.md. "Superblock window" is read as: the S consecutive documents of
   one superblock, the unit a search reads after it decides to open that superblock.

2. Hypothesis and mechanism. `bic_pfor32_sbd_res` stores document positions with binary interpolative coding (write
   the middle document in as few bits as the possible range allows, then recurse into both halves) in frames of 128
   postings, and stores each value as (superblock maximum - value) in patched chunks of 32. The directory from
   20261216-06 records only where things start and how many occupied superblocks came before; none of that depends on
   what the value bits mean. So the directory should cost exactly what it cost there, and the whole residual gain
   should survive.

3. Prediction, written before the run. Directory bytes, by arithmetic from the measured rows:
   block level +187,852,224 B at every S (16 B for each of 11,740,764 frames, 1.00 bit per posting);
   superblock level +7,282,372 / +5,494,292 / +4,037,100 B at S = 32 / 64 / 128.
   Totals: 2,763,845,907 / 2,726,484,668 / 2,692,526,847 B, that is +195.1 / +193.3 / +191.9 MB over
   `bic_pfor32_sbd_res` and -153.0 / -81.6 / -26.0 MB against `bic_pfor32_sbd_dir`.
   blocks= 2,313,889,579 / 2,385,327,571 / 2,440,957,992; superblocks= 449,956,328 / 341,157,097 / 251,568,855.

4. What changes, what stays fixed. Changes: the directory is appended to the `bic_pfor32_sbd_res` streams. Fixed:
   those streams stay byte-identical (the new `blocks` and `superblocks` start with them), and the directory layout
   is exactly that of `bic_pfor32_sbd_dir.rs`:
   - per frame of 128 postings, 16 bytes: last document, byte offset of the frame, bit offset of the frame's first
     value chunk, number of occupied superblocks before the superblock of the frame's first posting;
   - superblock level: one u32 bit offset per 8 chunks of 32 maxima (none for the first), then the u32 count m.
   Suggested implementation: move the directory-appending code of `bic_pfor32_sbd_dir.rs` into a `pub(super)` helper
   that takes an already encoded term, and call it from both formats, without changing any byte that
   `bic_pfor32_sbd_dir` writes. Do not make the directory smaller in this task.
   Also write a function `read_superblock(docs, sb, enc, j)` returning the superblock maximum and the postings of
   superblock j. It may use only the directory, at most two position frames (S is at most 128, so a superblock's
   postings span at most two), the value chunks those postings fall in, and one chunk of maxima. It must not call a
   whole-term decode. It returns (0, empty) for an empty superblock.
   Unit tests: `read_superblock` equals the full decode for every j, on: an empty term, one posting, a superblock
   crossing a frame boundary, a fully dense stretch, m above 256, random postings, S = 32, 64 and 128; both streams
   start with the `bic_pfor32_sbd_res` bytes; a flipped bit in each directory field of the second frame is
   detected by `decode_blocks`, as the existing tests do; `bic_pfor32_sbd_dir` output is unchanged.

5. Measurement and baseline. Exact stored bytes and a lossless round trip of all terms. Compare with
   `bic_pfor32_sbd_res` (no directory; the difference is the directory cost), `bic_pfor32_sbd_dir` (same directory,
   plain values), `t56_bitmap` (the other format with a counted directory) and dense `simdbp`. Report directory bytes
   separately for each level, as the difference from the 20261216-07 rows. Size only: read cost is not measured.

6. Success: totals equal the prediction to the byte, every term round-trips, `read_superblock` tests pass.
   Failure: any byte difference (find the cause before anything else; the arithmetic leaves no room for one) or a
   round-trip failure. Stop: if the helper cannot be shared without changing `bic_pfor32_sbd_dir` bytes, copy the
   code instead and say so.

7. Run time. About 4 minutes (20261216-06 took 174 s and 20261216-07 took 199 s for three geometries); planned 6.

### Task 20261224-04
id: 20261224-04
expected_minutes: 6
hard_limit_minutes: 18
geometry: 32/1,64/1,128/1

Format name to register: `clip64_bic_pfor32_sbd` (file `src/bs1/formats/clip64_bic_pfor32_sbd.rs`).
Benchmark: `bs1_bench --format clip64_bic_pfor32_sbd --sb 32,64,128`.

1. Question. Does cutting each term's list in two at a value of 64 save space: one list with every document and its
   value capped at 64, and a second list with only the documents above 64 and the amount above it? This is item 3 of
   Vishwath's queue (term impact decomposition by clipping, Mackenzie et al. 2022), first of two cutoffs.

2. Hypothesis and mechanism. Capping bounds the first list's values to 6 bits (stored as value - 1, 0 to 63), so large
   values no longer widen the chunks around them. The price has two parts. Documents above 64 have their position
   stored twice, and in the first list they still pay about 6 bits just to say "at the cap". From the measured value
   histogram, 337,458,209 of 1,500,950,638 postings (22.5 %) are above 64. That is too many for the saving to cover
   the price, so I expect a loss in bytes. The method was proposed for faster search with tighter bounds, not
   for size; this run measures what that would cost at block size 1.

3. Prediction, written before the run (64/1). Positions of the first list are the same 945.2 MB as today (estimated by
   subtraction in 20261216-03). Values of the first list: 6.2 bits each, 1,163 MB, against 1,334 MB today, saving about
   171 MB. Second list: positions about 7 bits each (a 22.5 % subset is sparser), 295 MB; values about 6.2 bits, 262 MB.
   blocks= about 2,665 MB (range 2,560 to 2,790) against 2,279.1 MB for `bic_pfor32_sbd`, about +386 MB.
   Total about 3,108 / 3,001 / 2,913 MB at 32 / 64 / 128. blocks= is the same at every S. superblocks= is exactly
   442,673,956 / 335,662,805 / 247,531,755, unchanged.
   Hard bound for checking: first-list values cost at most 6.25 bits each (32 x 6 bits plus an 8-bit header per 32).

4. What changes, what stays fixed. Baseline: `bic_pfor32_sbd` (plain values, no directory). Only the block level
   changes. For each term, `blocks` is:
   - u32: byte length of the first list;
   - first list: `write_positions` over all postings, then `write_values` over min(value, 64) - 1;
   - second list: `write_positions` over the postings with value > 64, then `write_values` over value - 65.
   A value of exactly 64 is only in the first list. The second list may be empty (its count is then 0). Reuse
   `write_positions` / `positions` from `bic_vpack32_sbd.rs` and `write_values` / `read_values` from
   `bic_pfor32_sbd.rs` unchanged. The superblock level is byte-identical to `bic_pfor32_sbd` (full maxima, positions
   derived from the first list). Take the cutoff from one constant or const generic, so a second cutoff later is a
   small change, but register only cutoff 64 now.
   Decode: read both lists; for a document in the second list the value is 65 + stored amount, and the first list must
   hold the cap for that document; return an empty list if it does not, or if a second-list document is missing from
   the first.
   Unit tests: empty term; one posting with value 1, 63, 64, 65, 255; all values at most 64 (second list empty); all
   above 64; random; superblocks equal `bic_pfor32_sbd`; a corrupted second-list value changes the decode.

5. Measurement and baseline. Exact bytes and round trip of all terms. Lead with the difference from `bic_pfor32_sbd` at
   each S, then `sb_high_nibble` (the other value-splitting row, but on a different position code, so say so), then
   dense `simdbp`. No directory is counted, so do not compare with the formats that include one.

6. Success (as a measurement): round trip on all terms, superblocks= unchanged, blocks= identical at every S and inside
   the range. As a size method it succeeds only if it beats `bic_pfor32_sbd` by 2 % (52 MB at 64/1); a loss is
   expected and is still the answer. If blocks= is below 2,560 MB, suspect missing bytes first. Stop: nothing beyond
   this one cutoff; the second cutoff is chosen after the review.

7. Run time. About 4 minutes (two BIC lists per term; `bic_pfor32_sbd` took 163 s); planned 6.

### Task 20261224-05
id: 20261224-05
expected_minutes: 8
hard_limit_minutes: 24
geometry: 32/1,64/1,128/1

Format name to register: `alt_dense_sparse` (file `src/bs1/formats/alt_dense_sparse.rs`).
Benchmark: `bs1_bench --format alt_dense_sparse --sb 32,64,128`.

1. Question. How small is an index with no bit-packing at all, if each list alternates between dense stretches (one byte
   per document, zeros included) and sparse stretches (uncompressed document and value pairs), with the boundaries
   placed where the data changes? This is item 4 of Vishwath's queue, method family 6, never tested here.
   Important: the preprint (arXiv 2611.28555) is not in the repo. This layout follows the one-line description in
   program.md, not the paper, and the report must say "in the style of", not "the preprint's format".

2. Hypothesis and mechanism. A dense stretch costs 1 byte per document, a sparse posting costs 3 bytes (2 for the
   document, 1 for the value). So dense wins where more than about a third of the documents are present. The document
   order (BP, which puts similar documents together) creates such stretches: from the BS1_1 occupancy counts, about
   561 M of 1,501 M postings (37 %) sit in aligned 32-document spans at least a third full. Placing boundaries freely
   should do a bit better than fixed groups. The other 63 % pay 24 bits each, so it should land far above the
   bit-coded formats, close to `t56_bitmap`, which uses fixed groups of 256 with 2-byte pairs and bit-packing.

3. Prediction, written before the run. Block level: with aligned 32-document spans the arithmetic is 967 MB dense plus
   940 M x 3 B = 2,821 MB sparse = 3,788 MB before headers. Free boundaries gain some, headers cost some: about
   3,700 MB (range 3,450 to 3,900), the same at every S. Superblock level at 64/1: about 700 MB (range 550 to 900; less
   certain, I have no run statistics for that level). Total at 64/1 about 4.4 GB (range 4.0 to 4.8) against
   4.529 GB for `t56_bitmap`. Bound: with everything sparse the block level is 4,503 MB plus region headers, and the
   chosen split can never cost more than that.

4. What changes, what stays fixed. A new layout, used the same way at both levels (documents at the block level,
   superblock numbers at the superblock level); the superblock level is stored, not derived. All integers little-endian.
   - An empty row is 0 bytes. Otherwise: u16 number of nonempty regions, where a region is 65,536 consecutive slots.
   - Region table, 10 bytes per nonempty region: u16 region number, u32 byte offset of its body from the start of the
     row, u16 number of dense stretches P, u16 number T of sparse postings after the last dense stretch.
   - Region body: P stretch headers of 6 bytes (u16 count of sparse postings before this dense stretch, u16 first slot,
     u16 length minus 1); then all sparse slots as u16; then all sparse values as u8; then all dense bytes, stretch
     after stretch, with 0 for an absent slot.
   Choosing the split: per region, the exact minimum with a two-state pass over the postings. S[i] and D[i] are the
   smallest cost of the first i postings with posting i sparse or dense. S[i] = min(S[i-1], D[i-1]) + 3.
   D[i] = min(D[i-1] + gap, D[i-1] + 7, S[i-1] + 7), where gap is slot(i) - slot(i-1) and 7 is a new 6-byte header plus
   the posting's own byte. Start with S = 0 and D = infinity. Keep one choice per state and walk back. Dense stretches
   start and end on a posting. On ties prefer continuing a dense stretch, then sparse, so the output is deterministic.
   No bit-packing and no compressed sparse stretches: those are the optional next step, after this row exists.
   Unit tests: empty; one posting at slot 0 and at the last slot; a full region of 65,536; a stretch crossing a region
   boundary (it must split there); alternating dense and isolated postings; random at densities 1 %, 33 %, 90 %;
   the encoded length equals the cost from the two-state pass plus table bytes; on short lists (up to 12 postings) the
   pass equals a brute-force search over all splits.

5. Measurement and baseline. Exact bytes per level and round trip of all terms. Main comparison: `t56_bitmap`, block and
   superblock level separately (also counted directory, fixed groups). Then dense `simdbp`, then
   `bic_pfor32_sbd_dir` as the smallest measured format with a directory. Say plainly what the directory covers: it
   jumps to a 65,536-slot region, and inside a region a reader still scans the stretch headers. That is weaker than
   `t56_bitmap`'s lookup, so a size win here is not a like-for-like win. Read cost is not measured.

6. Success: round trip on all terms, blocks= identical at every S and inside the range. Informative either way: below
   `t56_bitmap`'s 3,775 MB block level means free boundaries are worth more than 1-byte offsets and bit-packing; above
   it means the opposite. Failure: round-trip failure, or a block level above 4,503 MB plus headers (the split search
   is then wrong). Stop: do not add a finer directory or compression in this task.

7. Run time. No bit coding, but one extra pass over the postings per level; `t56_bitmap` took 96 s. About 3 to 5
   minutes; planned 8.

## Reports

### Report 20261224-03
id: 20261224-03
branch: exp/20261224-03
commit: 313ad7e
format: bic_pfor32_sbd_res_dir

##### What it stores
- The `bic_pfor32_sbd_res` streams, unchanged: document positions in binary interpolative coding (frames of 128 postings), each value as (superblock maximum - value) in patched chunks of 32, and the superblock maxima.
- Appended, with the same layout as `bic_pfor32_sbd_dir`: 16 bytes per frame (last document, frame byte offset, value chunk bit offset, count of earlier occupied superblocks); on the superblock level, sampled u32 offsets every 8 maxima chunks and the count m.
- `read_superblock(docs, sb, enc, j)` returns one superblock's maximum and postings through the directory, decoding at most two position frames; (0, empty) if the superblock is empty.

##### Tests and job
- Unit-test gate: PASS (241 passed, 0 failed, 1 ignored).
- New tests `boundaries`, `random_postings`, `corrupt_directory` pass at S = 32, 64, 128. The `bic_pfor32_sbd_dir` tests, including `directory_bytes_are_pinned`, still pass.
- Job: DONE, rc 0, 4 min 0 s (bs1_bench wall 234.2 s); 28,638 terms, 1,500,950,638 postings.

##### Measured rows (summary.json)
| geometry | total bytes | bits/posting | block bytes | superblock bytes | round trip |
|---|---|---|---|---|---|
| 32/1 | 2,763,845,907 | 14.7312 | 2,313,889,579 | 449,956,328 | yes |
| 64/1 | 2,726,484,668 | 14.5320 | 2,385,327,571 | 341,157,097 | yes |
| 128/1 | 2,692,526,847 | 14.3510 | 2,440,957,992 | 251,568,855 | yes |

##### Against the prediction and earlier rows (results.tsv)
- Totals, block bytes and superblock bytes all equal the prediction to the byte.
- Directory cost over `bic_pfor32_sbd_res` (20261216-07), block level: +187,852,224 B at every S.
- Superblock level: +7,282,372 / +5,494,292 / +4,037,100 B at S = 32 / 64 / 128.
- Smaller than `bic_pfor32_sbd_dir` (same directory, plain values) by 153,049,184 / 81,611,192 / 25,980,771 B.
- Smaller than `t56_bitmap` by 2,045,975,402 / 1,802,500,787 / 1,612,282,754 B.
- Dense `simdbp` is 14.2 / 13.7 / 13.5 times as large.

##### Surprises and unfinished
- No surprises in the sizes.
- Size only: read cost is not measured.
- `read_superblock` is checked by unit tests on small and synthetic lists, not on the full data (the benchmark's round trip uses the whole-term decode).
- `read_superblock` does not validate the directory; the corruption tests cover only the whole-level decodes.

### Report 20261224-04
id: 20261224-04
branch: exp/20261224-04
commit: d29fc66
format: clip64_bic_pfor32_sbd

##### What it stores
Each term's list is cut at value 64 and written as two lists, each with BIC positions and patched 32-value chunks:
- a 4-byte length of the first list;
- the first list: every posting, with value min(v, 64) - 1;
- the second list: only the postings with v > 64, with value v - 65.
The superblock level is the same as in `bic_pfor32_sbd`.

##### Tests
Unit-test gate: PASS (242 passed, 0 failed, 1 ignored). This includes the 5 tests of the new format: empty list and
values around the cut, second list empty or full, random postings, corrupted second-list value, contradicting lists.

##### Job
DONE, rc 0, 4 min 0 s for the whole job (bs1_bench itself: 189.0 s). 28,638 terms, 8,841,823 docs,
1,500,950,638 postings.

##### Measured rows
| geometry | total bytes | block bytes | superblock bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 3,120,686,858 | 2,678,012,902 | 442,673,956 | 16.6331 | yes |
| 64/1 | 3,013,675,707 | 2,678,012,902 | 335,662,805 | 16.0628 | yes |
| 128/1 | 2,925,544,657 | 2,678,012,902 | 247,531,755 | 15.5930 | yes |

##### Against the earlier runs
- vs `bic_pfor32_sbd` (20261216-05): **398,926,363 B larger** at every geometry (+14.7 % at 32/1, +15.3 % at 64/1,
  +15.8 % at 128/1). Cutting at 64 does not save space, so the size-success bar (2 % smaller) is not met.
- vs `sb_high_nibble` (20261215-07, a different position code): smaller by 118.6 MB (32/1), 100.2 MB (64/1) and
  95.2 MB (128/1).
- Dense `simdbp`: not compared in this report.
- No directory is counted, so do not compare with formats that include one.

##### Against the prediction
- The loss was expected. Block bytes are 2,678 MB (predicted 2,665, range 2,560 to 2,790).
- Total at 64/1 is 3,014 MB (predicted 3,001).
- Superblock bytes equal the predicted figures exactly, and block bytes are identical at every geometry.

##### Unfinished or not checked
- The summary does not split block bytes into first/second list or positions/values, so the predicted parts and
  the 6.25 bits per first-list value bound are not checked.
- Only cutoff 64 was run, as the task asked.

### Report 20261224-05
id: 20261224-05
branch: exp/20261224-05
commit: dfbde0e
format: alt_dense_sparse

##### What it stores
In the style of method family 6 (the preprint is not in the repo; this is not its format). No bit-packing; same layout for block and superblock levels.
Each list is cut into regions of 65,536 ids, with a 10-byte table entry per nonempty region (number, body offset, two counts).
Inside a region it alternates dense stretches (one byte per id, zeros included, 6-byte header each) with sparse postings (2-byte slot, 1-byte value).
A two-state pass picks the minimum-size split of each region. An empty list is 0 bytes.

##### Tests
- Unit-test gate: PASS. Log: `~/lsp-work/logs/orch/20261224-2234/20261224-05.gate.log` (library suite 73 passed, 0 failed; one test ignored in another suite).
- The format's own tests cover empty and single postings, exact byte layout, a full region, a region-boundary split, alternating dense/isolated postings, random densities 1/33/90 %, and the split pass against brute force (up to 12 postings).

##### Job
DONE, rc 0, 3 min 1 s (the benchmark itself reports 121.9 s). 28,638 terms, 8,841,823 docs, 1,500,950,638 postings.

| geometry | total bytes | block bytes | superblock bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 4,670,163,093 | 3,664,442,388 | 1,005,720,705 | 24.8918 | yes |
| 64/1 | 4,385,079,719 | 3,664,442,388 | 720,637,331 | 23.3723 | yes |
| 128/1 | 4,162,415,843 | 3,664,442,388 | 497,973,455 | 22.1855 | yes |

##### Against the prediction and baselines (from results.tsv)
- Success criteria met: 0 round-trip failures, block bytes identical at every S, block level 3,664 MB (predicted about 3,700, range 3,450 to 3,900; below the 4,503 MB all-sparse bound).
- Superblock at 64/1: 721 MB (predicted about 700, range 550 to 900). Total at 64/1: 4.385 GB (predicted about 4.4).
- vs `t56_bitmap` at 64/1: total 144 MB (3.2 %) smaller than 4.529 GB; block 111 MB smaller than 3,775 MB; superblock 33 MB smaller than 754 MB. Totals are also smaller at 32/1 and 128/1.
- vs `simdbp` at 64/1 (37.49 GB): about 8.5 times smaller.
- vs `bic_pfor32_sbd_dir` at 64/1 (2.808 GB): about 1.56 times larger.

##### Caveats and unfinished
- The size win over `t56_bitmap` is not like-for-like: this directory only jumps to a 65,536-id region, and a reader still scans the stretch headers inside it. That is weaker than `t56_bitmap`'s lookup.
- Read cost was not measured. Totals exclude the term dictionary.
- By the task's criterion, free boundaries are worth more here than 1-byte offsets plus bit-packing; the run does not separate how much each effect contributes.
- A finer directory and compressed sparse stretches were out of scope and not added.

## Decisions

### Decision 20261224-03
id: 20261224-03
decision: KEEP
reason: gate and round trip pass, bytes equal the prediction; smallest format with random access to one superblock (directory +7.6 %), but reading all superblock maxima of a term still decodes its positions
claim: provisional

### Decision 20261224-04
id: 20261224-04
decision: KEEP
reason: gate and round trip pass; negative size result, +398.9 MB vs bic_pfor32_sbd because documents above 64 are stored twice; cutoff 64 and this layout only
claim: provisional

### Decision 20261224-05
id: 20261224-05
decision: KEEP
reason: gate and round trip pass; 4.385 GB at 64/1, below t56_bitmap only through a coarser directory; uncompressed variant in the style of the preprint
claim: provisional
