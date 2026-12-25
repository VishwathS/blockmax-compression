# HANDOFF

Three sections, written by the orchestrator (orch/run_night.sh) and the planner. `## Queue` holds up to
3 task blocks, each headed `### Task <id>`, written by the planner in one task turn and run in order by the
coder. The coder's reports are copied into `## Reports` (`### Report <id>`) by the orchestrator. In one review turn
the planner writes one `### Decision <id>` block per reviewed task into `## Decisions`. The orchestrator reads the
`key: value` lines exactly as shown, so keep them at the start of a line. Before a new queue is written, the
orchestrator copies this whole file to `handoffs/<id>.md` for every task of the old queue.

## Queue

### Task 20261224-06
id: 20261224-06
expected_minutes: 6
hard_limit_minutes: 18
geometry: 32/1,64/1,128/1

Format name to register: `clip128_bic_pfor32_sbd` (file `src/bs1/formats/clip128_bic_pfor32_sbd.rs`).
Benchmark: `bs1_bench --format clip128_bic_pfor32_sbd --sb 32,64,128`.

1. Question. Does cutting each term's list in two at a value of 128, instead of 64, still cost space, and does the cost
   shrink in proportion to the number of documents stored twice? This is the second cutoff that item 3 of Vishwath's
   queue asks for (term impact decomposition by clipping, Mackenzie et al. 2022).

2. Hypothesis and mechanism. Every document above the cutoff has its position stored twice, and its first-list value
   still has to say "at the cap". At cutoff 64 that was 22.5 % of the postings and the net loss was 9.5 bits for each
   of them. From the measured value histogram, 57,383,123 of 1,500,950,638 postings (3.8 %) are above 128. If the loss
   per duplicated posting is about the same, the loss falls about six times. It should stay a loss, because patched
   chunks already keep large values apart without storing a second position.

3. Prediction, written before the run. Scaling: 57.38 M postings x 9.5 bits / 8 = 68 MB. Cross-check by parts
   (estimated): second-list positions about 9 bits each = 65 MB, second-list values about 6 bits = 43 MB, first-list
   values about 40 MB cheaper; net 68 MB.
   blocks= about 2,347 MB (range 2,309 to 2,400) against 2,279,086,539 for `bic_pfor32_sbd`, the same at every S.
   superblocks= exactly 442,673,956 / 335,662,805 / 247,531,755 at 32 / 64 / 128.
   Total about 2,790 / 2,683 / 2,595 MB.

4. What changes, what stays fixed. Baseline: `clip64_bic_pfor32_sbd` (20261224-04). Only the cutoff changes, 64 to 128.
   The layout is the same: u32 byte length of the first list; first list of all postings with value min(v, 128) - 1;
   second list of the postings with v > 128 with value v - 129. A value of exactly 128 is only in the first list.
   Superblock level unchanged. Preferred implementation: move the body of `clip64_bic_pfor32_sbd.rs` into functions
   generic over `const CUT: u8`, called by both formats, with the bytes of clip64 unchanged and none of its tests
   weakened.
   Unit tests: empty term; one posting with value 1, 127, 128, 129, 255; all values at most 128 (second list empty);
   all above 128; random; superblocks equal `bic_pfor32_sbd`; a corrupted second-list value changes the decode; clip64
   output is still pinned (for example by a small golden byte vector taken before the change).

5. Measurement and baseline. Exact bytes and round trip of all terms. Lead with the difference from `bic_pfor32_sbd` at
   each S, then from `clip64_bic_pfor32_sbd`, then dense `simdbp`. Give the net loss in bits per posting above the cutoff
   (blocks= difference x 8 / 57,383,123) next to the 9.5 bits at cutoff 64. No directory is counted.

6. Success (as a measurement): round trip on all terms, superblocks= unchanged, blocks= identical at every S and in the
   range. As a size method it succeeds only if it beats `bic_pfor32_sbd` by 2 % (52 MB at 64/1). If the loss per
   duplicated posting is far from 9.5 bits, the "duplicated positions" explanation is incomplete, and the report should
   say so. Two cutoffs do not prove a curve. Below 2,279 MB would be a surprise: check for missing bytes first. Stop: no
   third cutoff.

7. Run time. clip64 took 189 s in the benchmark, 4 minutes for the whole job; planned 6.

### Task 20261224-07
id: 20261224-07
expected_minutes: 6
hard_limit_minutes: 18
geometry: 32/1,64/1,128/1

Format name to register: `alt_dense_packed_sparse` (file `src/bs1/formats/alt_dense_packed_sparse.rs`).
Benchmark: `bs1_bench --format alt_dense_packed_sparse --sb 32,64,128`.

1. Question. In the alternating dense and sparse layout, how much space is saved by compressing the sparse postings and
   leaving the dense stretches as plain bytes? This is the optional part of item 4 of Vishwath's queue. As before, the
   preprint (arXiv 2611.28555) is not in the repo, so the report must say "in the style of".

2. Hypothesis and mechanism. In `alt_dense_sparse` each sparse posting costs 24 bits (2-byte slot, 1-byte value).
   Neighbouring sparse postings are close together, so the gap between them fits in far fewer than 16 bits. Packing
   gaps and values in chunks of 32, each at the width of its largest entry, should bring a sparse posting to about 17
   bits. Because sparse postings get cheaper, dense stretches are then worth it only where more than about half
   the documents are present, instead of a third, so the split has to be chosen again with the new price.

3. Prediction, written before the run. From the measured occupancy histogram, 395.3 M postings sit in 17.19 M aligned
   32-document spans that are at least half full: 550 MB as dense bytes. The other 1,105.7 M postings cost about 17.1
   bits (gap about 9.5, value about 7.4, chunk header 0.25; the gap width is a guess) = about 2,366 MB. Sum 2,916 MB;
   free boundaries saved about 3 % last time, so blocks= about 2,850 MB (range 2,600 to 3,150), the same at every S,
   against 3,664,442,388 for `alt_dense_sparse`.
   superblocks= about 780 / 560 / 390 MB at 32 / 64 / 128 (64/1 range 480 to 640) against 1,005.7 / 720.6 / 498.0 MB.
   Total at 64/1 about 3.41 GB (range 3.1 to 3.8).

4. What changes, what stays fixed. Baseline: `alt_dense_sparse` (20261224-05). Same regions of 65,536 slots, same u16
   region count, same 10-byte table entries, same 6-byte stretch headers, same plain dense bytes, same layout at both
   levels. Two changes that belong together:
   - Sparse storage. In each region body, the sparse slots and values are replaced by one stream. Take all sparse
     postings of the region in slot order, in chunks of 32 (the last may be shorter). First one header byte per chunk:
     low 5 bits = gap width g (0 to 16), high 3 bits = value width minus 1 (value width 1 to 8). Then, chunk after chunk
     in one bit stream (least significant bit first): the chunk's gaps at g bits each, then its values at the value
     width. Gap = slot - previous sparse slot - 1; for the region's first sparse posting it is the slot itself. Gaps run
     across dense stretches. Pad to a whole byte only at the end of the region's stream.
     Body order: stretch headers, chunk header bytes, bit stream, dense bytes. The number of sparse postings is T plus
     the stretch headers' "before" counts, and the stream length follows from the chunk headers, so nothing else is
     stored.
   - Split price. The same two-state pass, with a fixed price of 2 bytes per sparse posting instead of 3. The pass is
     now a rule of thumb, not an exact minimum, because the true price depends on the chunk; say so in the report. Do not
     tune the price.
   Leave `alt_dense_sparse.rs` output unchanged; sharing its split function with the price as a parameter is fine.
   Unit tests: empty; one posting at slot 0 and at slot 65,535; a full region; a stretch crossing a region boundary; 1,
   31, 32, 33 and 64 sparse postings; g = 0 (runs of consecutive sparse postings, such as 3 in a row) and g = 16; dense
   stretches between sparse postings of one chunk; random at 1 %, 33 %, 50 %, 90 %; one small region checked against
   hand-written bytes.

5. Measurement and baseline. Exact bytes per level and round trip of all terms. Lead with the difference from
   `alt_dense_sparse`, block and superblock level separately; then `pef` (3,152 MB at 64/1; it has no directory); then
   dense `simdbp`; then `bic_pfor32_sbd_res` as the bare best. If a unit test or debug counter can cheaply give the
   number of sparse postings on synthetic data, do not present it as a full-data figure.
   Directory: the table reaches only a 65,536-slot region. Inside it a reader walks stretch headers and now also decodes
   gaps from the region's start, so a read is more expensive than in the baseline. Read cost is not measured.

6. Success: round trip on all terms, blocks= identical at every S and in the range. The compression is worth it for size if
   blocks= falls by at least 10 % (366 MB). Below pef's block level (2,640 MB) would make this family competitive with
   the plain position coders. Failure: a round-trip failure, or blocks= above 3,664 MB (the packing or the split is then
   wrong). The run changes packing and split price together, so do not split the saving between them. Stop: no patched
   chunks, no finer directory, no second price.

7. Run time. `alt_dense_sparse` took 122 s, 3 minutes for the whole job; planned 6.

### Task 20261224-08
id: 20261224-08
expected_minutes: 6
hard_limit_minutes: 18
geometry: 32/1,64/1,128/1

Format name to register: `sb_containers` (file `src/bs1/formats/sb_containers.rs`).
Benchmark: `bs1_bench --format sb_containers --sb 32,64,128`.

1. Question. What does an index cost if every occupied superblock stores its documents either as a short array of
   positions or as a bitmap, whichever is smaller, and every superblock maximum can be read without touching the document
   level? This is item 5 of Vishwath's queue (array-or-bitmap containers, as in Roaring bitmaps: Chambi, Lemire, Kaser
   and Godin 2016), a method family with no measured row here yet.

2. Hypothesis and mechanism. Inside a superblock of S documents a position fits in one byte, and a bitmap costs S/8 bytes
   whatever it holds. So an array wins below S/8 documents and a bitmap wins from there on. At 64/1 half the occupied
   superblocks hold one document (one byte), while the clustered ones that the document order creates hit the 8-byte
   limit. Unlike the smallest formats here, superblock numbers are stored, not derived, so a search can read all
   superblock maxima of a term directly. The question is what that convenience costs.

3. Prediction, written before the run. The block level is exact arithmetic from the measured occupancy histogram: sum
   over occupied superblocks of min(documents, S/8), plus one byte per value (1,500,950,638):
   - 32/1: 924,934,550 + values = blocks= 2,425,885,188
   - 64/1: 975,751,660 + values = blocks= 2,476,702,298
   - 128/1: 1,016,714,959 + values = blocks= 2,517,665,597
   Superblock level: 2 bytes (maximum, count) for each of 462,324,076 / 347,872,002 / 254,622,657 occupied superblocks,
   which is exact, plus superblock numbers and chunk entries, which are estimated: about 1,415 / 1,016 / 715 MB
   (ranges 1,200 to 1,727 / 880 to 1,214 / 620 to 850; the upper ends are hard bounds, up to rounding).
   Total about 3.84 / 3.49 / 3.23 GB, against 4.529 GB at 64/1 for `t56_bitmap`.

4. What changes, what stays fixed. A new layout with raw one-byte values; no bit-packing, residuals or patching. All
   integers little-endian. A chunk is 256 consecutive superblocks; only chunks with a posting are stored.
   An empty term is 0 bytes at both levels. Otherwise `superblocks` is:
   - u16: number of stored chunks;
   - one 11-byte entry per stored chunk: u16 chunk number; u8 n - 1, where n is its number of occupied superblocks;
     u32 byte offset of the chunk's body in `superblocks`; u32 byte offset of the chunk's body in `blocks`;
   - one body per chunk: the occupied superblocks' numbers inside the chunk, as an array of n bytes if n < 32, otherwise
     as a 32-byte bitmap (least significant bit first); then n bytes of maxima; then n bytes of (documents - 1).
   `blocks` holds one body per chunk: first one container per occupied superblock, in order, then the raw values of all
   the chunk's postings in document order. A container for k documents is k bytes of offsets inside the superblock if
   k < S/8, otherwise a bitmap of S/8 bytes. The kind follows from k, so no flag is stored.
   To fetch one superblock: find its chunk entry, find its number in the chunk, then add up the container sizes and
   document counts of the superblocks before it (at most 255 count bytes). No posting before it is decoded.
   `decode_superblocks` must use only `enc.superblocks`.
   Unit tests: empty; one posting at document 0 and at the last document; superblocks with S/8 - 1, S/8, S/8 + 1 and S
   documents; chunks with 31, 32 and 256 occupied superblocks; a gap of whole empty chunks; a short last superblock;
   random at 1 %, 33 %, 90 %; encoded lengths equal the formula above; `decode_superblocks` still works when `enc.blocks`
   is emptied; one small term checked against hand-written bytes. Also a `read_superblock` helper that returns one
   superblock's maximum and postings through the entries, checked against the full decode for every superblock of the
   synthetic lists.

5. Measurement and baseline. Exact bytes per level and round trip of all terms. Lead with `t56_bitmap` (also finds a group
   without decoding earlier postings and also stores its superblock level separately; its groups are 256 documents), then
   `bic_pfor32_sbd_res_dir` (smallest format that can fetch one superblock, but it decodes all positions to read all
   maxima), then dense `simdbp`. State both abilities separately: fetch one superblock, and read all maxima of a term.
   Bytes only; read cost is not measured.

6. Success: round trip on all terms and blocks= equal to the three predicted numbers to the byte. As a method it is worth
   keeping in view if the 64/1 total is below `t56_bitmap` by 10 % (at most 4.076 GB). Failure: a round-trip failure, or
   blocks= off by any amount (then the layout or my arithmetic differs; find out which before reporting). Stop: do not
   compress values, maxima or counts in this task; the raw row has to exist first.

7. Run time. No bit coding; `t56_bitmap` took 96 s for the same three geometries. Planned 6 for the whole job.

## Reports

### Report 20261224-06
id: 20261224-06
branch: exp/20261224-06
commit: d73eebe
format: clip128_bic_pfor32_sbd

##### What it stores
- Each term's list is cut at value 128. `blocks` holds a u32 length of the first list, then two lists.
- First list: every posting, with value min(v, 128). Second list: only postings with v > 128, with the excess over 128.
- Both lists use BIC positions and patched 32-value chunks. Superblocks are the same as in `bic_pfor32_sbd`.
- Code is shared with `clip64_bic_pfor32_sbd`, with the cutoff as a parameter.

##### Tests and job
- Unit-test gate: PASS. All suites passed (87 lib tests, including the new format's); 1 opt-in stress test ignored.
- Job: DONE, rc 0, 3 min 0 s (benchmark 171.9 s over 28,638 terms, 1,500,950,638 postings).

##### Measured rows (excluding term dictionary; no directory counted)
| geometry | total bytes | bits/posting | round trip | blocks bytes | superblock bytes |
|---|---|---|---|---|---|
| 32/1 | 2,801,703,799 | 14.9330 | yes | 2,359,029,843 | 442,673,956 |
| 64/1 | 2,694,692,648 | 14.3626 | yes | 2,359,029,843 | 335,662,805 |
| 128/1 | 2,606,561,598 | 13.8929 | yes | 2,359,029,843 | 247,531,755 |

##### Against baselines (computed from the recorded rows)
- vs `bic_pfor32_sbd`: +79,943,304 B at every S (+2.94 % / +3.06 % / +3.16 % at 32 / 64 / 128). Size criterion (2 % smaller) not met.
- vs `clip64_bic_pfor32_sbd`: 318,983,059 B smaller at every S.
- vs `simdbp` at 64/1 (37,488,350,432 B): about 13.9 times smaller.
- Net loss per posting above the cutoff: 11.15 bits (79,943,304 x 8 / 57,383,123), against 9.5 bits at cutoff 64.

##### Against the prediction
- superblocks: exactly as predicted. blocks: identical at every S, 2,359 MB, inside the 2,309 to 2,400 range but
  12 MB above the 2,347 MB point estimate. Totals are likewise about 12 MB above the predicted 2,790 / 2,683 / 2,595 MB.

##### Surprising or unfinished
- The loss shrank by about 4.0 times (319 + 80 = 399 MB at cutoff 64, 80 MB at 128), less than the predicted 6 times,
  because the loss per duplicated posting rose from 9.5 to 11.15 bits (about 17 % higher).
- So a fixed cost per duplicated position does not fully explain it. The cause was not measured (positions vs values
  were not split out). Two cutoffs do not establish a curve.
- The posting count above 128 (57,383,123) is the task's figure from the value histogram, not recounted here.

### Report 20261224-07
id: 20261224-07
branch: exp/20261224-07
commit: 05f3053
format: alt_dense_packed_sparse

Stores (in the style of the preprint's alternating dense/sparse layout, not a reproduction): a table of 65,536-slot regions.
Dense stretches are plain bytes, one per slot. The other (sparse) postings are slot gaps and values, bit-packed in chunks of
32 at each chunk's largest width. Same layout for blocks and superblocks. The dense/sparse split uses a fixed price of
2 bytes per sparse posting (baseline: 3), so it is a rule of thumb, not an exact minimum.

Tests: unit-test gate PASS (261 passed, 0 failed, 1 ignored), including the 8 new tests for this format.
Job: DONE, rc 0, 3 min 0 s (benchmark itself 127.8 s); 28,638 terms, 1,500,950,638 postings.

Measured (summary.json):
| geometry | total bytes | block bytes | superblock bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 3,500,903,961 | 2,741,245,247 | 759,658,714 | 18.6597 | yes |
| 64/1 | 3,298,530,428 | 2,741,245,247 | 557,285,181 | 17.5810 | yes |
| 128/1 | 3,137,371,451 | 2,741,245,247 | 396,126,204 | 16.7220 | yes |

Against alt_dense_sparse (20261224-05):
- Blocks, same at every S: -923,197,141 B (-25.2 %).
- Superblocks at 32 / 64 / 128: -246.1 / -163.4 / -101.8 MB.
- Total at 64/1: -1,086,549,291 B (-24.8 %).

Against other rows in results.tsv at 64/1:
- pef (3,152,205,848): +146.3 MB (+4.6 %); blocks +100.8 MB, superblocks +45.5 MB. This format is still larger.
- simdbp, dense (37,488,350,432): about 11.4 times smaller.
- bic_pfor32_sbd_res (2,533,138,152): +765.4 MB (1.30 x).

Against the prediction: blocks 2,741 MB (predicted about 2,850, range 2,600-3,150), total at 64/1 3.30 GB (predicted
about 3.41, range 3.1-3.8). Superblocks 760 / 557 / 396 MB (predicted about 780 / 560 / 390). All consistent.
The 10 % block saving that would make compression worthwhile was met; blocks did not get below pef's 2,640 MB.

Limits and unfinished:
- Packing and split price changed together, so the saving cannot be divided between them.
- The number of sparse postings and their actual cost in bits were not measured on the full data.
- Read cost is not measured. A read walks stretch headers and decodes gaps from the region's start (this decoder unpacks
  the whole region), so it should cost more than in the baseline.
- Size only; no patched chunks, finer directory or second price were tried. Term dictionary is excluded from the bytes.

### Report 20261224-08
id: 20261224-08
branch: exp/20261224-08
commit: cfb76ad
format: sb_containers

Stores: for each occupied superblock, its documents as a one-byte-per-document array (fewer than S/8 documents) or
an S/8-byte bitmap, plus raw one-byte values. Superblock numbers, maxima and counts are kept separately, in chunks
of 256 superblocks with an 11-byte entry each. No bit-packing or compression of values.

Tests: unit-test gate PASS (1 stress test ignored by design). The five sb_containers tests pass: empty and single
postings; container thresholds and short last superblock; chunk sizes and empty chunks; random densities; hand-written
bytes. They check lengths, round trip, maxima with `blocks` emptied, and `read_superblock`.

Job: DONE, rc 0, 3 min 1 s total (benchmark 136.6 s); 28,638 terms, 1,500,950,638 postings.

| geometry | total bytes | block bytes | superblock bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 3,801,040,943 | 2,425,885,188 | 1,375,155,755 | 20.2594 | yes |
| 64/1 | 3,455,593,380 | 2,476,702,298 | 978,891,082 | 18.4182 | yes |
| 128/1 | 3,199,697,065 | 2,517,665,597 | 682,031,468 | 17.0542 | yes |

Against the task's prediction: block bytes match all three numbers exactly. Superblock bytes (1,375 / 979 / 682 MB)
are inside the predicted ranges, a little under the point estimates (1,415 / 1,016 / 715 MB).

At 64/1, from earlier runs' summaries:
- `t56_bitmap` 4,528,985,455 B: this format is 23.7 % smaller, so the success bar (at most 4.076 GB) is met.
- `bic_pfor32_sbd_res_dir` 2,726,484,668 B: this format is 26.7 % larger.
- `simdbp` (dense) 37,488,350,432 B: this format is about 10.8 times smaller.

Abilities: one superblock can be fetched without decoding other postings; all maxima of a term are read from the
superblock level alone. Read cost was not measured (bytes only).

Worth knowing:
- Fetching one superblock reads every count byte of its chunk (up to 256), not only those before it, because the
  values start after all the containers. The task text said "at most 255".
- `read_superblock` also expands the chunk's superblock numbers into a new list on each call. It is a correctness
  helper, not a speed-ready reader.

## Decisions

### Decision 20261224-06
id: 20261224-06
decision: KEEP
reason: gate PASS, job rc 0, all rows round-trip yes; negative for size: +79.9 MB vs bic_pfor32_sbd at every S (loss 5.0 times smaller than at cutoff 64, not 4.0 as the report says)
claim: provisional

### Decision 20261224-07
id: 20261224-07
decision: KEEP
reason: gate PASS, job rc 0, all rows round-trip yes; 3.299 GB at 64/1, 24.8 % below the uncompressed version, 4.6 % above pef; packing and split price changed together
claim: provisional

### Decision 20261224-08
id: 20261224-08
decision: KEEP
reason: gate PASS, job rc 0, all rows round-trip yes, blocks= equal to the prediction to the byte; 3.456 GB at 64/1, smallest measured row with both one-superblock access and direct reads of all maxima, 9.6 % above pef
claim: provisional
