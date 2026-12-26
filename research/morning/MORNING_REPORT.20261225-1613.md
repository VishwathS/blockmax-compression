# Morning report: night 20261224-2234 (REAL NIGHT)

Written 2026-12-25 by the planner. The report for the previous night is kept in
`research/morning/MORNING_REPORT.20261224-1809.md`.

Night: 2026-12-24 22:34 to 2026-12-25 03:19, budget 8 h (until 06:34). Ten tasks ran, all were kept and merged into
`explore/bs1`, and all ten claims are **provisional**. Two queued tasks did not run. Stop reason: the coder reached its
cap of 20 runs (two per task).

**Every result below is size and correctness only.** `decode_proxy_ns` is NA in every row, so nothing here says how fast
any layout is to search.

Words used throughout: "64/1" means superblocks of 64 documents and blocks of 1 document. "Dense SIMDBP" is Parker's
format with one value stored per term per document, zeros included (37.488 GB at 64/1, measured). `pef` is our simplified
partitioned Elias-Fano inverted list (3.152 GB at 64/1). "Bare" means no directory is counted, so a reader starts at the
beginning of the term.

## 1. Summary

The smallest bare layout did not change: 2.533 GB at 64/1, 0.068 x dense SIMDBP. What improved is the layouts a reader
can jump around in. Fetching one superblock without decoding the term from its start now costs 2.726 GB at 64/1
(was 2.808 GB). That layout still cannot give search what it reads first, all superblock maxima of a term, without
decoding every document position. Storing the superblock positions as well fixes that and brings the total to 2.864 GB
(0.076 x dense SIMDBP, 9.1 % below `pef`). The other methods tested were larger: splitting lists by value, alternating
dense and sparse stretches, array-or-bitmap containers, OptPFD positions and our reconstruction of the T56 hybrid.
A Huffman code on plain values is 40 MB smaller than the bare best at 128/1, but larger at 32/1 and 64/1, and its values
can only be decoded from the start of the term. The biggest unknown is now read cost, which overnight size runs cannot settle.

## 2. Tasks tried

Triples are 32/1, 64/1, 128/1. All ten tasks passed the test gate, finished with return code 0, and gave back every term
exactly in every row. The decision was KEEP for all ten. KEEP means the format is correct and its row stays in the
record; it does not mean the format won. Totals in GB; exact bytes are in `results.tsv`.

| id | format | question | prediction | result | claim | one-line reason |
|---|---|---|---|---|---|---|
| 20261224-03 | `bic_pfor32_sbd_res_dir` | What does a directory cost on the smallest layout? | 2.764 / 2.726 / 2.693 GB (exact sum of earlier rows) | equal to the byte; directory +195.1 / +193.3 / +191.9 MB (about +7.6 %) | provisional | smallest layout that can fetch one superblock; reading all maxima still decodes all positions |
| 20261224-04 | `clip64_bic_pfor32_sbd` | Does moving the part of each value above 64 to a second list save space? | about +386 MB vs `bic_pfor32_sbd` | 3.121 / 3.014 / 2.926 GB, **+398.9 MB** at every size | provisional, **negative** | 22.5 % of postings are above 64 and get their position stored twice |
| 20261224-05 | `alt_dense_sparse` | How big are alternating dense and sparse stretches, uncompressed? | about 4.4 GB at 64/1 | 4.670 / 4.385 / 4.162 GB | provisional | 39 % above `pef` at 64/1; sparse postings cost 24 bits each |
| 20261224-06 | `clip128_bic_pfor32_sbd` | Does a cutoff of 128 lose less? | about +68 MB | 2.802 / 2.695 / 2.607 GB, **+79.9 MB** at every size | provisional, **negative** | 5.0 x less loss than cutoff 64, still a loss |
| 20261224-07 | `alt_dense_packed_sparse` | How much does packing the sparse stretches save? | about 3.41 GB at 64/1 | 3.501 / 3.299 / 3.137 GB | provisional | 25 % smaller than unpacked, 4.6 % above `pef` at 64/1 |
| 20261224-08 | `sb_containers` | How big is an array or a bitmap per superblock, with plain values? | 3.84 / 3.49 / 3.23 GB | 3.801 / 3.456 / 3.200 GB | provisional | allows both kinds of read (part 3), but 9.6 % above `pef` at 64/1 |
| 20261225-01 | `optpfd_pfor32_sbd` | What do positions cost in OptPFD, a non-recursive codec? | about +180 MB (105 to 293) | 2.877 / 2.770 / 2.682 GB, +155.3 MB | provisional | +0.83 bits per posting vs interpolative coding; not shown to be faster |
| 20261225-02 | `bic_huff_sbd` | How far are packed values from one Huffman code per term? | about -96 MB (-39 to -152) | 2.656 / 2.549 / 2.460 GB, -66.2 MB | provisional, reference only | -0.35 bits per value vs patched plain values; vs the bare best +86.8 / +15.4 / -40.2 MB |
| 20261225-03 | `t56_fdir` | How big is the T56 hybrid with a fixed directory, as real bytes? | 7.241 / 6.939 / 6.708 GB (exact model) | equal to the byte | provisional, reference only | half of the document level is directory; our reconstruction, not checked against Parker's code |
| 20261225-04 | `bic_pfor32_sbp_res_dir` | What does it cost to make all superblock maxima readable without the document level? | +202 / +138 / +92 MB | 2.967 / 2.864 / 2.782 GB, +203.1 / +137.3 / +89.3 MB | provisional | smallest measured layout with a path for both reads |

**NOT RUN**, still in `HANDOFF.md` with their predictions. They are done first next night; you do not need to do anything.

| id | format | question | prediction |
|---|---|---|---|
| 20261225-05 | `bic_huff_sbd_res` | How much does the bare best leave in its values? Huffman code on residuals, a yardstick only | about 2.421 / 2.407 / 2.385 GB, wide range |
| 20261225-06 | `simple8b_pfor32_sbd` | What do positions cost in Simple8b, a second non-recursive codec? | about 2.928 / 2.821 / 2.733 GB |

No task is held for review.

Claims are provisional because the reviewer's objections were partly answered by narrowing the claim, not by new
evidence. The recurring limits are: no read cost, one dataset in one document order (BP), splits into positions and
values estimated by subtraction, and single-superblock reads tested on synthetic lists only. The full lists are under
"Challenges <id>" in the NOTEBOOK session log.

## 3. Method catalogue changes

Search needs two different reads, and tonight showed that a layout can have one without the other:
- **One superblock:** get the maximum and the block values of one superblock without decoding the term from its start.
- **All maxima:** get every superblock maximum of a term without touching the document level.

"Yes" means the layout allows it. It does not mean it is fast. The names are built from parts: `bic` = document
positions in binary interpolative coding (write the middle document in as few bits as the possible range needs, then
repeat for each half), `pfor32` = values packed in chunks of 32 with outliers stored apart, `sbd` = superblock positions
derived from the document positions, `sbp` = superblock positions stored, `res` = store superblock maximum minus value,
`dir` = with a directory.

| new format | the name in plain words | one superblock? | directory bytes counted? | all maxima? |
|---|---|---|---|---|
| `bic_pfor32_sbd_res_dir` | the bare best plus 16 bytes per 128 postings saying where things start | Yes | Yes, 195.1 / 193.3 / 191.9 MB | No, decodes all document positions |
| `bic_pfor32_sbp_res_dir` | the row above plus a stored list of the occupied superblocks | Yes by layout; no reader of its own yet | Yes. The new list itself has no directory and is read from its start | Yes, checked on all terms |
| `sb_containers` | "superblock containers": each superblock's documents as a list of one-byte positions, or as a bitmap when there are S/8 or more. Plain one-byte values | Yes | Yes, an 11-byte entry per 256 occupied superblocks plus counts | Yes |
| `t56_fdir` | "T56, fused directory": groups of 256 documents stored as (position, value) pairs if at most 56 are nonzero, otherwise bit-packed, with a fixed 100-byte record per 32 groups | Yes by layout; no single-group reader written | Yes, about half of the document level | Yes |
| `alt_dense_sparse` | dense stretches (one byte per document) alternate with sparse postings (position and value) | Only coarsely: a jump to a region of 65,536 documents, then a walk | Yes, 10 bytes per region | Superblock level is stored on its own |
| `alt_dense_packed_sparse` | the same, with sparse postings stored as bit-packed gaps and values | Only coarsely, as above | Yes, as above | Yes |
| `clip64_bic_pfor32_sbd`, `clip128_bic_pfor32_sbd` | "clipped": a first list with values capped at 64 or 128, and a second list with the excess of the larger ones | No | No directory | No |
| `optpfd_pfor32_sbd` | document gaps packed 128 at a time at one width, larger gaps stored as exceptions | No | No directory | No |
| `bic_huff_sbd` | one Huffman code per term for the values, so frequent values get short codes | No, values are decoded from the term's start | No directory | No |

What changed in our understanding, by family:
- **Splitting by value** (term impact decomposition, Mackenzie et al. 2022): loses at both cutoffs in this two-list
  layout. The paper aims at speed, not size, so this does not contradict it.
- **Alternating dense and sparse:** measured twice, still behind `pef`. Both rows are only in the style of
  arXiv 2611.28555, because the paper is not in the repo. They are not a verdict on it.
- **Directories:** the residual saving survives whole when a directory is added.
- **Status downgrades:** "understood" became provisional for the T56 hybrid at 128/8 and for relative quantization,
  since no fresh reviewer had challenged either.
- **Correction to the last morning report:** it listed `pef` as having counted random access through its partition
  headers. The notebook now treats `pef` as having no directory, so part 4 does not list it as a layout with access.
  I did not recheck the `pef` code for this report.

## 4. Current best per geometry, against SIMDBP

Measured by the frozen benchmark on bp_spladev3 in BP order, term dictionary excluded, all provisional. The three tables
are not interchangeable, because the layouts allow different reads. Dense SIMDBP is 39.190 / 37.488 / 36.440 GB. It is a
weak baseline at block size 1, since it mostly stores zeros, and it is not the layout behind Parker's estimate of about
5.5 to 6 GB.

**Bare: no directory, not usable for search as it is.** Unchanged tonight.

| geometry | layout | bytes | vs dense SIMDBP | vs `pef` |
|---|---|---:|---:|---:|
| 32/1 | `bic_pfor32_sbd_res` | 2,568,711,311 | 0.0655 x | -23.2 % |
| 64/1 | `bic_pfor32_sbd_res` | 2,533,138,152 | 0.0676 x | -19.6 % |
| 128/1 | `bic_pfor32_sbd_res` | 2,500,637,523 | 0.0686 x | -16.7 % |

At 128/1 `bic_huff_sbd` is smaller (2,460,395,893 B). It is left out because its values can only be decoded from the
start of the term, while packed chunks can be skipped by their headers.

**With random access to one superblock, directory counted.** New tonight (20261224-03).

| geometry | layout | bytes | vs dense SIMDBP | vs previous best of this group |
|---|---|---:|---:|---:|
| 32/1 | `bic_pfor32_sbd_res_dir` | 2,763,845,907 | 0.0705 x | -153.0 MB |
| 64/1 | `bic_pfor32_sbd_res_dir` | 2,726,484,668 | 0.0727 x | -81.6 MB |
| 128/1 | `bic_pfor32_sbd_res_dir` | 2,692,526,847 | 0.0739 x | -26.0 MB |

**With both reads: one superblock, and all maxima.** New tonight (20261225-04).

| geometry | layout | bytes | vs dense SIMDBP | vs `pef` | vs `sb_containers` |
|---|---|---:|---:|---:|---:|
| 32/1 | `bic_pfor32_sbp_res_dir` | 2,966,907,376 | 0.0757 x | -11.3 % | -834.1 MB |
| 64/1 | `bic_pfor32_sbp_res_dir` | 2,863,819,563 | 0.0764 x | -9.1 % | -591.8 MB |
| 128/1 | `bic_pfor32_sbp_res_dir` | 2,781,849,487 | 0.0763 x | -7.3 % | -417.8 MB |

`sb_containers` stays the fallback if decoding turns out too slow: it uses plain bytes and decodes no earlier posting.
Most of the lead over it was inherited from earlier position and residual work, not gained by tonight's change.

The 128/8 best is unchanged: the T56 hybrid with a fixed directory, 2.644 GB. It is the only layout here whose search
latency has been measured.

## 5. Morning questions (defaults already applied)

The four that matter most today are 30, 9, 12 and 19(d). The numbers are those in NOTEBOOK.md. No program.md guard event
happened, so every question below comes from the notebook.

New tonight:

| no. | question or proposed program.md change | default applied |
|---|---|---|
| 30 | The queue in program.md is used up. **Change:** the next queue is 20261225-05 and -06, then a supervised session for the access simulator, and no new size-only refinement of the interpolative/patched layouts until a read cost is measured | Exactly that |
| 28 | Queue items 1 to 5 are tested and item 6 is on hold. **Change:** new queue of (a) stored superblock positions, (b) Huffman on residuals, (c) Simple16 or Simple8b positions, then the simulator | Ran in that order, at most 2 tasks per method family. (a) is done, (b) and (c) are the two queued tasks |
| 25 | No live queue after 6 tasks. **Change:** (a) a fast position codec, (b) entropy-coded values, (c) T56 with a fused directory, then the simulator | Ran (a) to (c); all done |
| 23 | Queue item 6 (pick a format by list length) cannot beat the per-term minimum already measured, which saved 0.15 MB at 64/1. **Change:** item 6 counts only if it chooses among new candidates, or it is dropped | Not run over the old candidates |
| 22 | "With" and "without" a directory hides three different abilities. **Change:** every catalogue entry states the one-superblock read and the all-maxima read separately, and "searchable" requires both | Table titled "random access to one superblock"; coarse directories are in neither group |
| 19 | Four points on your queue. (a) Item 2 (high 4 bits at the superblock level) was already measured on 2026-12-15 as `sb_high_nibble`: did you want it on top of the newer layouts? (b) Is "superblock-window directory" the fetch of one superblock's documents? (c) Item 4 was built from your one-line description. (d) `parker_emails.md` is still an empty template: could you paste his emails in? | (a) treated as done; (b) yes, with the 20261216-06 directory; (c) row labelled "in the style of"; (d) relied on the summary in research-planner.md |

Still open from earlier nights:

| no. | question or proposed program.md change | default applied |
|---|---|---|
| 18 | **Change:** count refinement rounds per stack of layouts, and freeze the interpolative/patched stack until a fast position codec, an entropy-coded value row and a measured T56 row exist | Your newer queue took priority. All three rows now exist, so this freeze has ended; question 30 proposes the next one |
| 14 | **Change:** let a format write its own counters file (positions, values, headers), which the frozen benchmark would not check | Splits are estimated by subtraction and labelled so; only block and superblock bytes are quoted as measured |
| 12 | Could you put arXiv 2611.28555, or its key layout, in research/? | The two alternating rows are "in the style of" only |
| 11 | **Change:** any format whose reads need a rank or an offset must count an access aid, or report "bare" and "with aid" totals | Applied: the notebook and part 4 keep them apart |
| 10 | **Change:** in program.md's reference table, replace the wrong 2.884 GB "superblock high nibble" row with the measured 3.114 GB, and add a measured compressed inverted index as a second reference | Lead with dense SIMDBP, give `pef` beside it, and quote the 1.5 to 2 GB inverted index as unverified |
| 9 | Which layout does Parker's estimate of about 5.5 to 6 GB at 64/1 assume? Our T56 reconstruction measures 6.939 GB, so his is probably different | Lead with dense SIMDBP and never call our reconstruction his |
| 8 | program.md asks for a `pairs` reference row (plain position and value, about 5 bytes per posting) | Skipped; it is a sanity format, never a candidate |

## 6. Plan for the next session

1. Run the two queued tasks, 20261225-05 then -06. Each benchmark is planned at 8 minutes.
   - -05 shows how much is left in the values. A saving above about 100 MB at 64/1 means better value coding is worth
     more rounds. Below 40 MB means the patched chunks are already close.
   - -06 gives a second price for a non-recursive position codec, so that family does not rest on OptPFD alone.
2. **With you present:** build the access simulator, which counts what each layout must read and decode for real query
   terms. First comparison: `bic_pfor32_sbp_res_dir`, `sb_containers` and dense SIMDBP, for both kinds of read. This
   decides whether the layouts of about 2.9 GB can be used at all.
3. Until then, no new size-only refinement of the interpolative/patched layouts (question 30).

LACONIC, the second model, is still untested because it needs data. For another unattended night, program.md needs a new
queue, because only the two tasks above are ready.

## 7. What went wrong

- **Coder run cap.** The coder reached 20/20 runs (10 to implement, 10 to report) at 02:55, and the night stopped at
  03:19 with 3 h 15 min of budget left. Two tasks stayed queued. At two runs per task the cap allows ten tasks.
- **Idle time: 3 h 27 min of the 4 h 45 min.** All of it was the orchestrator's own pacing of planner runs, not a usage
  limit, while the coder had nothing queued.

  | from | to | length | waiting for |
  |---|---|---|---|
  | 22:57 | 23:02 | 5 min | next queue |
  | 23:19 | 23:31 | 12 min | review |
  | 23:35 | 00:55 | 81 min | next queue |
  | 01:17 | 01:24 | 7 min | review |
  | 01:27 | 02:48 | 81 min | next queue |
  | 02:55 | 03:17 | 21 min | review |

- **Planner runs: 16 of 20** (task 4, devil's advocate 4, review 4, step back 4). This morning turn is exempt.
- **Usage limits:** none hit, so no usage-limit wait.
- **Failed runs:** none. Every agent turn worked on its first attempt, all 10 gates passed and all 10 jobs ended with
  return code 0. The slowest job, 20261225-01, took 9 minutes against 8 expected, inside its 24-minute limit.
- **Permission refusals: 5 in the night's agent logs, plus 3 in this morning turn.** No turn failed because of them.
  - Coder reports for 20261224-04 and -07: `cargo fmt --version` and `cargo fmt --help`.
  - Planner task turns 2 and 3 and review 2: `awk` commands over `results/bs1/study.tsv`.
  - This turn: three compound shell commands on logs and notes. I then used Read and Grep instead.
- **Disk and load:** no event. Disk free was 135 GB at every check, above the 30 GB floor. Available memory was 60 GB
  at every check, and the highest one-minute load logged was 2.31. No wait for a busy machine.
- **program.md guard:** no events. All pushes logged in the night log went through.
- **One arithmetic slip, caught in review:** the coder's report for 20261224-06 said cutoff 128 loses 4.0 times less than
  cutoff 64. The right number is 5.0 (398.9 / 79.9).
