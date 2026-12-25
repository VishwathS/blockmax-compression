# HANDOFF

Three sections, written by the orchestrator (orch/run_night.sh) and the planner. `## Queue` holds up to
3 task blocks, each headed `### Task <id>`, written by the planner in one task turn and run in order by the
coder. The coder's reports are copied into `## Reports` (`### Report <id>`) by the orchestrator. In one review turn
the planner writes one `### Decision <id>` block per reviewed task into `## Decisions`. The orchestrator reads the
`key: value` lines exactly as shown, so keep them at the start of a line. Before a new queue is written, the
orchestrator copies this whole file to `handoffs/<id>.md` for every task of the old queue.

## Queue

### Task 20261225-04
id: 20261225-04
expected_minutes: 8
hard_limit_minutes: 24
geometry: 32/1,64/1,128/1

Format name to register: `bic_pfor32_sbp_res_dir` (file `src/bs1/formats/bic_pfor32_sbp_res_dir.rs`; "sbp" = superblock
positions stored). Benchmark: `bs1_bench --format bic_pfor32_sbp_res_dir --sb 32,64,128`.

1. Question. What does it cost to let a reader get all superblock maxima of a term without touching the document level,
   when the rest of the index is our smallest layout with a directory? Serves the goal: search reads all superblock
   maxima first, and the smallest measured layout that allows both kinds of read (`sb_containers`) is far from the best.

2. Hypothesis and mechanism. Today the superblock level stores only the maxima; which superblocks they belong to is
   derived by decoding every document position. Storing the list of occupied superblock numbers as well removes that
   dependency. Interpolative coding should store this list more cheaply than the lab's partitioned Elias-Fano did,
   because occupied superblocks also come in runs, and a run costs almost nothing.

3. Prediction, written before the run. There are about 462 / 348 / 255 million occupied superblocks at 32 / 64 / 128
   (estimated from bits per maximum). Lab Elias-Fano spent 241.9 / 163.9 / 107.3 MB on their numbers (measured,
   20261215-10). Interpolative coding was 17 % smaller on document positions, so about 202 / 138 / 92 MB here (range:
   from 30 % below the Elias-Fano numbers up to equal).
   blocks= exactly 2,313,889,579 / 2,385,327,571 / 2,440,957,992 (same bytes as `bic_pfor32_sbd_res_dir`).
   superblocks= 449,956,328 / 341,157,097 / 251,568,855 (same row) plus 4 bytes per non-empty term (at most 114,552)
   plus the new positions: about 652 / 479 / 344 MB.
   Total about 2,966 / 2,865 / 2,785 MB (at 64/1 between 2,841 and 2,891).

4. What changes, what stays fixed. Baseline: `bic_pfor32_sbd_res_dir` (20261224-03). Only the superblock level changes.
   For a non-empty term it becomes: a u32 with the byte length of the old superblock bytes; the old superblock bytes,
   unchanged (maxima, sampled offsets, count); then `bic_vpack32_sbd::write_positions` applied to the list of
   occupied superblock numbers (the first fields of `superblock_maxima`). An empty term stores what the baseline stores.
   `enc.blocks` stays byte-identical, including its rank field. `decode_superblocks` must use `enc.superblocks` only and
   never read `enc.blocks`. `decode_blocks` may rebuild the old superblock bytes and call the baseline.
   Unit tests: `enc.blocks` equals the baseline's; the old superblock bytes are found unchanged inside the new ones;
   `decode_superblocks` gives the right answer when `enc.blocks` is replaced by an empty vector; the existing
   `read_superblock` works on the recovered old bytes; empty term, one posting, more than 128 and more than 256 occupied
   superblocks, dense and sparse lists. Existing helpers may be made `pub(super)`; do not change their behaviour.

5. Measurement and baseline. Exact bytes and round trip of all terms. Lead with the superblocks= difference from
   `bic_pfor32_sbd_res_dir` in MB and in bits per occupied superblock. Then the total against `sb_containers` (3,801.0 /
   3,455.6 / 3,199.7 MB, the smallest measured row whose layout allows both reads), dense `simdbp`, and `pef`.

6. Success: round trip on all terms, blocks= exact, and a total below `sb_containers` at every S. Failure of the
   hypothesis: the new positions cost more than lab Elias-Fano's. Suspicious: less than half of the Elias-Fano numbers;
   check for missing bytes first. Limits to state in the report: there is no directory over the new superblock
   positions, so they are read from the term's start; read cost is not measured. Stop: do not remove the rank field
   (4 bytes per 128 postings, 46,963,056 B by arithmetic) and do not tune the directory in this task.

7. Run time. The baseline took 234 s in the benchmark; planned 8 minutes, hard limit 24.

### Task 20261225-05
id: 20261225-05
expected_minutes: 8
hard_limit_minutes: 24
geometry: 32/1,64/1,128/1

Format name to register: `bic_huff_sbd_res` (file `src/bs1/formats/bic_huff_sbd_res.rs`).
Benchmark: `bs1_bench --format bic_huff_sbd_res --sb 32,64,128`.

1. Question. How many bytes does the smallest index still leave in its values? Our best stores residuals (superblock
   maximum minus value) in patched chunks of 32. This row codes the same residuals with one Huffman code per term. It
   is a yardstick, not a proposed layout. Serves the goal: values are about half of the smallest index.

2. Hypothesis and mechanism. Every occupied superblock has at least one posting equal to its maximum, so at least 31 /
   23 / 17 % of residuals are 0 at S = 32 / 64 / 128 (estimated from the counts). Huffman can give that one symbol a code
   of 1 to 3 bits wherever it occurs. A patched chunk charges it the chunk's width unless nearly the whole chunk is
   small. Against this, chunks adapt to neighbouring postings, while one code per term ignores posting order.

3. Prediction, written before the run. Entropy sketch: the zero / nonzero choice costs about 0.89 / 0.78 / 0.66 bits, and
   a nonzero residual about 6.7 to 6.85 bits (a guess, close to the 6.76 estimated for plain values under Huffman).
   That gives about 5.5 / 6.0 / 6.35 bits per value against 6.29 / 6.67 / 6.97 for patched residuals (estimated by
   subtraction), a saving of about 148 / 126 / 116 MB. The range is wide, 40 to 190 MB at each S.
   blocks= about 1,978 / 2,071 / 2,137 MB. superblocks= exactly 442,673,956 / 335,662,805 / 247,531,755.
   Total about 2,421 / 2,407 / 2,385 MB.

4. What changes, what stays fixed. Baseline: `bic_pfor32_sbd_res` (20261216-07). Only the coder of the residual stream
   changes, from patched chunks to the Huffman stream of `bic_huff_sbd`, reused as it is: that coder's symbols are 1 to
   255, so store residual + 1 (residuals are 0 to 254) and subtract 1 when decoding. Same code table layout, 15-bit
   limit, one code per term, codes in posting order. Positions, derived superblock positions and the superblock
   level are unchanged. Make existing helpers `pub(super)` where needed, without changing behaviour. No fallback to
   plain values for any term, no second code table, no context.
   Unit tests: positions and superblocks bytes equal those of `bic_pfor32_sbd_res`; the value bytes equal those
   `bic_huff_sbd` writes for the list with values replaced by residual + 1; empty term; one posting; all residuals 0;
   residual 254 (values 255 and 1 in one superblock); random lists at S = 32, 64, 128.

5. Measurement and baseline. Exact bytes and round trip of all terms. Lead with the blocks= difference from
   `bic_pfor32_sbd_res` in MB and bits per value (difference x 8 / 1,500,950,638): the value coder is the only change. Then
   the difference from `bic_huff_sbd` (what residuals are worth under the same coder), then dense `simdbp` and `pef`.

6. Success (as a measurement): round trip on all terms and superblocks= exact. Reading the result: a saving above about
   100 MB at 64/1 means better value coding is worth more rounds; below 40 MB means patched residuals are already close
   to what a code that ignores order can do. If it is larger than the baseline, neighbouring values matter more than the
   zero peak. A saving above 190 MB: check for missing bytes first. It stays out of the Current best table because a
   value can only be reached by decoding from the term's start. Stop: no restart points or context in this task.

7. Run time. `bic_huff_sbd` took 196 s and residuals added about 20 % before; planned 8 minutes, hard limit 24.

### Task 20261225-06
id: 20261225-06
expected_minutes: 8
hard_limit_minutes: 24
geometry: 32/1,64/1,128/1

Format name to register: `simple8b_pfor32_sbd` (file `src/bs1/formats/simple8b_pfor32_sbd.rs`).
Benchmark: `bs1_bench --format simple8b_pfor32_sbd --sb 32,64,128`.

1. Question. How many bytes do document positions cost in Simple8b, a word-based codec from Parker's list? Serves the
   goal: with OptPFD it gives two measured prices for non-recursive position codecs at block size 1, not one.

2. Hypothesis and mechanism. Simple8b packs as many gaps as fit into each 64-bit word: 4 bits say how many gaps the word
   holds, and all of them get the same width. It adapts every word, where OptPFD uses one width for 128 gaps, and
   it has a special word for 120 zero gaps in a row (a dense run). Against this, a single large gap limits a whole
   word, 4 of every 64 bits are the selector, and each block's last word is partly empty. We expect these losses to
   outweigh the finer adaptation, so slightly larger than OptPFD.

3. Prediction, written before the run. Positions cost about 1.1 bits per posting more than interpolative coding (a
   judgement; OptPFD measured +0.83). One bit is 187.6 MB, so about +206 MB, range +140 to +340 MB.
   blocks= about 2,485 MB (range 2,419 to 2,619) against 2,279,086,539 for `bic_pfor32_sbd`, the same at every S.
   superblocks= exactly 442,673,956 / 335,662,805 / 247,531,755. Total about 2,928 / 2,821 / 2,733 MB.

4. What changes, what stays fixed. Baseline: `bic_pfor32_sbd` (20261216-05); the layout is that of `optpfd_pfor32_sbd`
   (20261225-01) with another payload codec. Keep the u32 posting count, blocks of 128, and two varints per block (last
   document minus `lo`, payload byte length). The payload is `lab::simple::s8b_encode` of the same gaps (document minus
   previous minus 1; the first one minus `lo`; the last document's gap is not stored again). A block with one posting
   has an empty payload. Block values (`bic_pfor32_sbd::write_values` / `read_values`), derived superblock positions and
   the superblock level are unchanged. Do not change `lab::simple` or `optpfd_pfor32_sbd` behaviour.
   Unit tests: value bytes and superblocks bytes equal those of `bic_pfor32_sbd`; blocks= identical at every S; empty
   term; first and last document alone; 127, 128, 129 and 257 postings; a fully dense run (the 120-zero word is used);
   gaps wider than 20 bits; random lists.

5. Measurement and baseline. Exact bytes and round trip of all terms. Lead with the blocks= difference from
   `bic_pfor32_sbd` in MB and bits per posting (positions are the only change), beside OptPFD's +155,343,334 B in the same
   container. Then dense `simdbp`, `pef` and the bare best `bic_pfor32_sbd_res`. No directory is counted.

6. Success (as a measurement): round trip on all terms, superblocks= exact, blocks= identical at every S. If it is below
   OptPFD, adapting per word matters more than the partly empty last words, and family 1's cheapest non-recursive codec
   changes. Above +340 MB, Simple8b is dropped for positions at block size 1. Smaller than the baseline would be a
   surprise: check for missing bytes first. Do not claim it is faster: nothing here measures read cost. Stop: no
   tuning of block size, header or selectors, and no Simple16 variant in this task.

7. Run time. The baseline took 163 s and OptPFD 506 s in the benchmark; planned 8 minutes, hard limit 24.

## Reports

### Report 20261225-04
id: 20261225-04
branch: exp/20261225-04
commit: d412d5d
format: bic_pfor32_sbp_res_dir

**What it stores.** The document level is the same as in `bic_pfor32_sbd_res_dir`. For a non-empty term, the
superblock level holds a u32 length, then the baseline's superblock bytes unchanged, then the list of occupied
superblock numbers in binary interpolative coding. Superblock maxima can now be read without the document level.

**Tests.** Unit-test gate PASS, including the 3 new tests (`empty_and_single`, `many_occupied_superblocks`,
`dense_and_sparse`). They cover `decode_superblocks` with `enc.blocks` empty and `read_superblock` on the
recovered old bytes.

**Job.** DONE, rc 0, 4 min 0 s (228.8 s in the benchmark; 8 min planned).
28,638 terms, 8,841,823 docs, 1,500,950,638 postings. Term dictionary not counted.

| geometry | total bytes | blocks= | superblocks= | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 2,966,907,376 | 2,313,889,579 | 653,017,797 | 15.8135 | yes |
| 64/1 | 2,863,819,563 | 2,385,327,571 | 478,491,992 | 15.2640 | yes |
| 128/1 | 2,781,849,487 | 2,440,957,992 | 340,891,495 | 14.8271 | yes |

**Against the baseline (20261224-03).** `blocks=` is exactly equal. `superblocks=` grows by 203.1 / 137.3 / 89.3 MB
at S = 32 / 64 / 128 (includes the u32 per non-empty term, at most 0.11 MB).
- Per occupied superblock that is about 3.5 / 3.2 / 2.8 bits. The counts (462 / 348 / 255 million) are the task's
  estimates, not measured here.
- Lab Elias-Fano spent 241.9 / 163.9 / 107.3 MB on these numbers, so this is 16-17 % smaller, in line with the
  predicted 202 / 138 / 92 MB.

**Other rows (totals).**
- `sb_containers`: this format is smaller by 834.1 / 591.8 / 417.8 MB.
- `pef`: smaller by 377.7 / 288.4 / 220.5 MB.
- dense `simdbp`: about 13 times smaller.

**Against the task's criteria.** Success: all terms round trip, `blocks=` is exact, and the total is below
`sb_containers` at every S. The totals are within 4 MB of the predicted 2,966 / 2,865 / 2,785 MB.

**Limits and notes.**
- There is no directory over the new superblock positions, so they are read from the term's start.
- Read cost was not measured.
- `decode_blocks` copies both byte vectors before calling the baseline. This does not change sizes, but it would
  matter if this decoder were timed.
- As instructed, the rank field was kept and the directory was not tuned.
- Nothing is unfinished.

## Decisions

### Decision 20261225-04
id: 20261225-04
decision: KEEP
reason: gate PASS, job rc 0, all terms round-trip at 32/1, 64/1 and 128/1, document level byte-identical to the baseline, added superblock positions counted (+203.1 / +137.3 / +89.3 MB, as predicted)
claim: provisional
