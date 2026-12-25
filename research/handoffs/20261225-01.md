# HANDOFF

Three sections, written by the orchestrator (orch/run_night.sh) and the planner. `## Queue` holds up to
3 task blocks, each headed `### Task <id>`, written by the planner in one task turn and run in order by the
coder. The coder's reports are copied into `## Reports` (`### Report <id>`) by the orchestrator. In one review turn
the planner writes one `### Decision <id>` block per reviewed task into `## Decisions`. The orchestrator reads the
`key: value` lines exactly as shown, so keep them at the start of a line. Before a new queue is written, the
orchestrator copies this whole file to `handoffs/<id>.md` for every task of the old queue.

## Queue

### Task 20261225-01
id: 20261225-01
expected_minutes: 8
hard_limit_minutes: 24
geometry: 32/1,64/1,128/1

Format name to register: `optpfd_pfor32_sbd` (file `src/bs1/formats/optpfd_pfor32_sbd.rs`).
Benchmark: `bs1_bench --format optpfd_pfor32_sbd --sb 32,64,128`.

1. Question. How many bytes does it cost to store document positions with a simpler block codec (OptPFD) instead of
   binary interpolative coding, the smallest but slowest position coder we have? No such codec has a measured row at
   block size 1. Serves the goal: it prices a position coder that search might afford.

2. Hypothesis and mechanism. OptPFD stores the gaps between neighbouring documents. In each block of 128 postings it
   picks one bit width, packs the low bits of every gap at that width, and stores the few larger gaps separately as
   exceptions. Decoding is a plain unpack, a patch loop and a running sum, with no recursion. It should be larger than
   interpolative coding, because one width serves a whole block that mixes dense runs and jumps, while interpolative
   coding adapts at every document. This lab version also pays a 4-byte header per block (0.25 bits per posting).

3. Prediction, written before the run. Positions cost 5.04 bits per posting with interpolative coding and 6.07 with
   the lab's partitioned Elias-Fano (both estimated by subtraction). OptPFD: about 6.0 bits, range 5.6 to 6.6 (a
   judgement, not a model). One bit per posting is 187.6 MB, so the block level grows by about 180 MB (105 to 293).
   blocks= about 2,459 MB (range 2,384 to 2,572) against 2,279,086,539 for `bic_pfor32_sbd`, the same at every S.
   superblocks= exactly 442,673,956 / 335,662,805 / 247,531,755 at 32 / 64 / 128.
   Total about 2,902 / 2,795 / 2,707 MB.

4. What changes, what stays fixed. Baseline: `bic_pfor32_sbd` (20261216-05). Only the payload of each position block
   changes. Keep the u32 posting count, blocks of 128, and the two varints per block (last document as a gap from
   `lo`, payload byte length). The payload becomes `lab::optpfd::pfd_encode` of the gaps of the block's other documents:
   each document minus the previous one minus 1, the first one minus `lo`. The last document's gap is not stored again,
   as in the baseline. A block with one posting has an empty payload (length 0). Block values (`bic_pfor32_sbd::
   write_values` / `read_values`), derived superblock positions and the superblock level are unchanged; make existing
   helpers `pub(super)` where needed. `pfd_decode` may read a word past its input: decode from a zero-padded copy or
   guard it, and do not store padding. Do not change what `src/lab/optpfd.rs` writes.
   Unit tests: empty term; one posting (document 0 and the last document); 127, 128, 129 and 257 postings; a fully
   dense run; one very large gap in a dense block; random lists; blocks= identical for S = 32, 64, 128; superblocks and
   the value bytes equal `bic_pfor32_sbd`; a corrupted gap changes the decode.

5. Measurement and baseline. Exact bytes and round trip of all terms. Lead with the blocks= difference from
   `bic_pfor32_sbd`, in MB and in bits per posting (difference x 8 / 1,500,950,638): positions are the only change, so
   it is a measured difference. Then dense `simdbp`, `pef`, and the bare best `bic_pfor32_sbd_res`. No directory is
   counted.

6. Success (as a measurement): round trip on all terms, superblocks= exact, blocks= identical at every S. As a
   candidate for a searchable layout it is interesting if the extra cost is at most 190 MB (about 1 bit per posting, no
   worse than lab partitioned Elias-Fano). Above 293 MB, the "one width per 128" loss is larger than assumed. Smaller
   than the baseline would be a surprise: check for missing bytes first. Do not claim it is faster: nothing here
   measures read cost. Stop: no tuning of block size or header.

7. Run time. `bic_pfor32_sbd` took 163 s in the benchmark. The encoder tries every width for each block, so planned 8.

### Task 20261225-02
id: 20261225-02
expected_minutes: 8
hard_limit_minutes: 24
geometry: 32/1,64/1,128/1

Format name to register: `bic_huff_sbd` (file `src/bs1/formats/bic_huff_sbd.rs`).
Benchmark: `bs1_bench --format bic_huff_sbd --sb 32,64,128`.

1. Question. How many bytes do our packed value chunks leave on the table, compared with a per-term Huffman code? Values
   are about half of the smallest index and we have no entropy-coded reference for them. This row is a yardstick for
   value coders, not a proposed layout.

2. Hypothesis and mechanism. A Huffman code gives frequent values short codes and rare values long ones, so it follows
   the real distribution of a term's values. Packing charges every value in a chunk the same width apart from its
   exceptions. Small values are common here (27 % of postings are below 16), so Huffman should win. It ignores the
   order of the postings, so if neighbouring values are strongly alike, chunk packing recovers part of that gap.

3. Prediction, written before the run. The entropy of the value histogram over all terms together
   (`results/bs1/study.tsv`) is about 6.83 bits, a hand calculation from its bit-length classes. A code per term cannot
   have a higher entropy on average than one shared by all terms. Guess for the per-term entropy: about 6.55 bits,
   plus about 0.03 for whole-bit codes and at most 0.02 for the code tables, so about 6.6 bits against about 7.11 for
   patched chunks (estimated by subtraction).
   Block level: about 96 MB smaller. blocks= about 2,183 MB (range 2,127 to 2,240) against 2,279,086,539 for
   `bic_pfor32_sbd`, the same at every S. superblocks= exactly 442,673,956 / 335,662,805 / 247,531,755.
   Total about 2,626 / 2,519 / 2,431 MB. At 128/1 that would be below the bare best (2,500,637,523 B); at 64/1
   (2,533,138,152 B) it would be close to a tie.

4. What changes, what stays fixed. Baseline: `bic_pfor32_sbd` (20261216-05). Only the block-level value stream changes.
   After the unchanged position bytes, a non-empty term stores: one byte M (its largest value); the code lengths of
   values 1..=M as 4-bit numbers, two per byte, 0 = value not used; then one canonical Huffman code per posting in
   posting order, padded to a byte at the end of the term. Code lengths are limited to 15 bits and optimal under that
   limit (package-merge). A term with a single distinct value uses length 1. The decoder rebuilds the codes from the
   lengths; a lookup table built per call is fine. Positions and the superblock level are unchanged. No fallback to
   another coder and no use of the superblock maxima.
   Unit tests: empty term; one posting with value 1 and with 255; one distinct value many times; all 255 values equally
   often; very skewed counts (Fibonacci-like) that would need more than 15 bits without the limit; code lengths satisfy
   the Kraft equality when there are at least two symbols; random lists; the position prefix and superblocks equal
   `bic_pfor32_sbd`; blocks= identical for S = 32, 64, 128; a flipped code bit changes the decode.

5. Measurement and baseline. Exact bytes and round trip of all terms. Lead with the blocks= difference from
   `bic_pfor32_sbd` in MB and bits per value (difference x 8 / 1,500,950,638), then the bare best `bic_pfor32_sbd_res`
   at each S, then dense `simdbp` and `pef`. The benchmark has no counters, so the share of the code tables is only
   bounded: at most 129 bytes x 28,638 terms = 3.7 MB.

6. Success (as a measurement): round trip on all terms, superblocks= exact, blocks= identical at every S. If it saves
   more than 52 MB (2 % of the 64/1 total), packed chunks are a weak baseline for values and earlier value gains should
   be described that way. If it saves less than 20 MB or loses, neighbouring values are alike enough that chunk widths
   already capture most of it. Above 2,240 MB: check the code construction first. State in the report that
   it has no way to reach a value without decoding the term's codes from the start, and that this is an upper bound on
   the per-term entropy, not a lower limit for coders that use context. Stop: no residuals and no context models here.

7. Run time. The baseline took 163 s; bit-serial decoding of 1.5 billion codes adds to that, so planned 8.

### Task 20261225-03
id: 20261225-03
expected_minutes: 6
hard_limit_minutes: 18
geometry: 32/1,64/1,128/1

Format name to register: `t56_fdir` (file `src/bs1/formats/t56_fdir.rs`).
Benchmark: `bs1_bench --format t56_fdir --sb 32,64,128`.

1. Question. What does the current best 128/8 layout (sparse/dense groups with a fused directory) cost at block size 1
   when it is really encoded and measured? So far that number (6.939 GB at 64/1) is a size model, yet it is our
   comparison closest to Parker's own hybrid.

2. Hypothesis and mechanism. Each level of a term is cut into groups of 256 slots. A group is stored as (position,
   value) byte pairs if it has at most 56 nonzeros and the pairs are smaller, otherwise bit-packed. The fused directory
   keeps everything needed to find 32 groups in one 100-byte record, so a read needs only the record and the group. It
   has entries for empty groups too. At block size 1 only 18 % of document groups are occupied, so most directory bytes
   describe nothing: about 3.09 GB of directory against 3.08 GB of data at the document level.

3. Prediction, written before the run, exact to the byte (BS1_1 and BS1_2 models): each row costs 48 bytes + 100 bytes
   per started 32 groups + the group payload.
   blocks= 6,172,531,606 at every S. superblocks= 1,068,466,260 / 766,039,074 / 534,996,462 at 32 / 64 / 128.
   Total 7,240,997,866 / 6,938,570,680 / 6,707,528,068 B.

4. What changes, what stays fixed. Baseline: `t56_bitmap` (20261216-02). Only the directory changes; the group payload
   bytes and the sparse/dense rule are the same. Row layout: 16-byte header (row length in slots as u32, payload bytes
   as u32, 8 zero bytes); one 100-byte record per started 32 groups: u32 start of the record's first payload in
   2-byte words, 32 kind bytes (0 = empty, 1-8 = packed at that width, 8 + count = pairs), 32 u16 word offsets from that
   start; the payload; 32 zero bytes. The last record is padded with empty entries. A term with no postings still
   stores its full directory, as in the model. Both levels use the same layout. The decoder must find each group through
   its record, not by walking the payload. Preferred implementation: share the group encode and decode code with
   `t56_bitmap.rs`, whose output must not change and whose tests must not be weakened.
   Unit tests: empty term; 1, 32 and 33 groups; a partial last group; counts of 56 and 57; the tie between pairs and
   packing (15 and 16 ones); a full record of 8-bit packed groups (largest relative offset); random lists; row length
   equals the formula in item 3; payload bytes equal those of `t56_bitmap`.

5. Measurement and baseline. Exact bytes and round trip of all terms. Lead with dense `simdbp` (39.190 / 37.488 /
   36.440 GB), then `t56_bitmap` (4.810 / 4.529 / 4.305 GB; the difference is directory bytes only), then `pef`.

6. Success: round trip on all terms and equality with the model at both levels and every S. Any difference is a finding:
   report which level and how many bytes per row, and do not adjust the format to match. This is a reference row and
   cannot become the best. Our layout follows the lab's description of the fused directory; it is not checked byte for
   byte against Parker's code, so the report must not call it Parker's format. Stop: no other threshold.

7. Run time. `t56_bitmap` took 96 s in the benchmark; this writes about 2.4 GB more, so planned 6.

## Reports

### Report 20261225-01
id: 20261225-01
branch: exp/20261225-01
commit: 6cd6104
format: optpfd_pfor32_sbd

##### What it stores
`bic_pfor32_sbd` with one change: document positions use OptPFD instead of binary interpolative coding.
`blocks` holds a u32 posting count, then per 128 postings the block's last document (as a gap), the payload
length, and the gaps between the other documents, packed at one bit width with larger gaps as exceptions.
Block values and the superblock level are unchanged. Superblock positions are derived from the documents.

##### Tests
Unit-test gate: PASS (gate log: 276 passed, 0 failed, 1 ignored). The format's own tests cover empty and
one-posting lists, block boundaries, dense runs and large gaps, random lists, identical `blocks` across S,
superblocks and value bytes equal to `bic_pfor32_sbd`, and a corrupted gap changing the decode.

##### Job
DONE, rc 0, 9 min 0 s (benchmark wall 505.7 s). 28,638 terms, 8,841,823 docs, 1,500,950,638 postings.

##### Measured rows (no term dictionary or directory counted)
| geometry | total bytes | block bytes | superblock bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 2,877,103,829 | 2,434,429,873 | 442,673,956 | 15.3348 | yes |
| 64/1 | 2,770,092,678 | 2,434,429,873 | 335,662,805 | 14.7645 | yes |
| 128/1 | 2,681,961,628 | 2,434,429,873 | 247,531,755 | 14.2947 | yes |

##### Against the task
- Cost of OptPFD positions: `blocks` is 155,343,334 B (155.3 MB, 0.828 bits/posting) larger than
  `bic_pfor32_sbd` (2,279,086,539), the same at every S. This is under the 190 MB "interesting" limit.
- Adding that to the estimated 5.04 bits for interpolative positions gives about 5.87 bits (predicted 6.0,
  range 5.6 to 6.6). `blocks` is inside the predicted range (2,384 to 2,572 MB), slightly below its 2,459 centre.
- Success checks met: round trip on all terms, superblocks exactly as predicted, `blocks` identical at every S.
- Totals vs `bic_pfor32_sbd_res` (bare best): larger by 308.4 / 237.0 / 181.3 MB at S = 32 / 64 / 128.
- Totals vs `pef`: smaller by 467.5 / 382.1 / 320.4 MB (`pef` differs in more than positions).
- Totals vs dense `simdbp` (39.19 / 37.49 / 36.44 GB): far smaller.

##### Surprises and unfinished
- The benchmark took 505.7 s against 162.7 s for `bic_pfor32_sbd`. This is close to the planned 8 minutes.
  The task expected encoder width search to cost time, but the cause was not measured.
- Read speed was not measured, so these rows say nothing about whether OptPFD positions decode faster.

### Report 20261225-02
id: 20261225-02
branch: exp/20261225-02
commit: 4fe978a
format: bic_huff_sbd
##### What it stores
- Block level: the same BIC position bytes as `bic_pfor32_sbd`, then per non-empty term the largest value M, a 4-bit
  code length for each value 1..=M, and one canonical Huffman code (at most 15 bits) per posting.
- Superblock level: unchanged from `bic_pfor32_sbd`.
- A value cannot be reached without decoding the term's codes from the start. This is a yardstick, not a layout.
##### Tests
- Gate PASS (orchestrator's log; not rerun in this turn): 278 passed, 0 failed, 1 ignored.
- The new unit tests pass: edge cases, length limit, Kraft equality, random lists, position prefix and superblocks
  equal to `bic_pfor32_sbd`, blocks identical for S = 32, 64, 128, flipped code bit.
##### Job
DONE, rc 0; 4 min 0 s by the orchestrator (benchmark wall 196.2 s; planned 8 min). All 28,638 terms,
1,500,950,638 postings.
##### Measured (summary.json); blocks = 2,212,864,138 B at every geometry
| geometry | total B | superblocks B | bits/posting | round trip |
|---|---|---|---|---|
| 32/1 | 2,655,538,094 | 442,673,956 | 14.1539 | yes |
| 64/1 | 2,548,526,943 | 335,662,805 | 13.5835 | yes |
| 128/1 | 2,460,395,893 | 247,531,755 | 13.1138 | yes |
##### Against earlier rows (results.tsv)
- vs `bic_pfor32_sbd`: blocks 66.2 MB smaller = 0.353 bits per value, at every S. Superblocks are byte-exact.
- vs bare best `bic_pfor32_sbd_res` (ours minus theirs): 32/1 +86.8 MB, 64/1 +15.4 MB, 128/1 -40.2 MB.
- vs `pef`: smaller by 689.1 / 603.7 / 542.0 MB. vs dense `simdbp`: smaller by 36.53 / 34.94 / 33.98 GB.

##### Reading and surprises
- The saving was less than predicted: 66 MB against about 96 MB. blocks= is still inside the predicted range
  (2,127 to 2,240 MB).
- It is above the task's 52 MB line (2 % of the 64/1 total), so by that rule packed chunks are a weak baseline for
  values, and earlier value gains should be described that way.
- Why it fell short is not known: the benchmark has no counters, so neither the per-term entropy nor the code-table
  share was measured (tables are at most 3.7 MB).
- This is an upper bound on per-term order-0 entropy (including code overhead), not a lower limit for coders that
  use context.
- At 128/1 it is below the bare best in bytes but has no single-value access, so it is not a like-for-like win.
- Nothing unfinished; no residuals or context models were tried, as the task required.

### Report 20261225-03
id: 20261225-03
branch: exp/20261225-03
commit: 80b773c
format: t56_fdir

##### What it stores
Block and superblock levels use the same layout. Each term's row is cut into groups of 256 slots.
A group with at most 56 nonzeros is stored as (position, value) byte pairs when that is smaller,
otherwise bit-packed (same group bytes as `t56_bitmap`).
A directory holds one 100-byte record per 32 groups, empty groups included: where the record's data starts,
32 kind bytes (empty, packed width or pair count) and 32 two-byte offsets.
Each row also has a 16-byte header and 32 zero bytes at the end.

##### Tests
Gate: PASS. Its log shows 277 tests passed, 0 failed, 1 ignored (the opt-in stress test).
This includes 6 `t56_fdir` tests: empty terms, group counts and a partial last group, the pair/packing thresholds,
the largest offset, decoding controlled by the records, and random lists.
They also check the row-length formula and that payload bytes equal those of `t56_bitmap`.

##### Job
DONE, rc 0, 2 min 0 s (the benchmark itself reports 100.6 s; 6 min was planned).
28,638 terms, 8,841,823 docs, 1,500,950,638 postings (bp_spladev3).

##### Measured rows
| geometry | total bytes | block bytes | superblock bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 7,240,997,866 | 6,172,531,606 | 1,068,466,260 | 38.5942 | yes |
| 64/1 | 6,938,570,680 | 6,172,531,606 | 766,039,074 | 36.9823 | yes |
| 128/1 | 6,707,528,068 | 6,172,531,606 | 534,996,462 | 35.7508 | yes |

##### Reading the result
- All block, superblock and total bytes equal the size model's prediction in the task, to the byte.
- Against `t56_bitmap`, this is about 2.4 GB larger at every geometry (64/1: 6,938,570,680 vs 4,528,985,455 B).
  Per the task, only the directory differs.
- This is a reference row, not a candidate for best.
- The layout follows the lab's description of a fused directory. It has not been checked byte for byte against
  Parker's code, so it should not be called Parker's format.

##### Not done
- No read cost or speed was measured. The decoder added here decodes whole rows; there is no single-group read function.

## Decisions

### Decision 20261225-01
id: 20261225-01
decision: KEEP
reason: gate PASS, all terms round-trip; OptPFD positions cost 155.3 MB (0.83 bits per posting) more than interpolative ones, an upper bound for this lab layout; read cost unmeasured
claim: provisional

### Decision 20261225-02
id: 20261225-02
decision: KEEP
reason: gate PASS, all terms round-trip; per-term Huffman values save 66.2 MB (0.35 bits per value) over patched plain values; a reference without access inside a term, not a new best
claim: provisional

### Decision 20261225-03
id: 20261225-03
decision: KEEP
reason: gate PASS, all terms round-trip; equal to the size model to the byte (6.939 GB at 64/1); a reference row, our reconstruction and not Parker's format
claim: provisional
