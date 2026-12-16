# Morning report: night 20261215-2219 (REAL NIGHT)

Written 2026-12-16 by hand, from the records, in place of the fallback the orchestrator wrote at 05:16 (the planner
was out of usage, so its morning turn failed). The fallback is kept in `research/morning/MORNING_REPORT.20261216-0516.fallback.md`.
Sources: `results.tsv` rows of tasks 20261215-06 to 20261216-07, `research/handoffs/` (HANDOFF.md history), the four
"Step back" sections and the Challenges lists in `NOTEBOOK.md`, `bmc-exp/.orch/<id>/objections.md`, `decisions.tsv` and
the review commits on `explore/bs1`, and `logs/orch/20261215-2219/`.

Night: 2026-12-15 22:19 to 2026-12-16 05:17, budget 6 h (stop at 04:19). 12 tasks done, all KEEP and merged into
`explore/bs1`, all claims **provisional**. Stop reason: the planner hit its usage limit at 01:46 and stayed limited past
the end of the budget. **Every result below is size and correctness only.** `decode_proxy_ns` is NA, so nothing here
says anything about speed.

## 1. Summary

At block size 1 the best index got much smaller tonight. At 64/1 it went from 3.152 GB (`pef`, the reference) to
**2.533 GB** (`bic_pfor32_sbd_res`), -19.6 %. Against Parker's SIMDBP stored densely (measured tonight: 37.488 GB at 64/1)
that is 0.068 x. Most of the gain came from four changes stacked on the same layout:
- values packed in small chunks;
- superblock positions not stored, because they follow from the block positions;
- block positions in binary interpolative coding;
- values as residuals against the superblock maximum, in patched chunks.

The catch: **that best layout has no way to jump to one superblock's window.** To read superblock j's maximum, a
reader first has to decode all of the term's positions up to j. Task 20261216-06 measured what a directory costs on the
previous best: +193 MB at 64/1, about 1 bit per posting. So **the smallest layout with random access is
`bic_pfor32_sbd_dir`, 2.808 GB at 64/1.** That is -10.9 % vs `pef`, which has random access through its partition
headers. Two more results:
- Choosing the smallest format per term gains nothing (-0.15 MB).
- Parker's T56 hybrid with a full directory costs 4.529 GB at 64/1.

The last step back says the night drifted into eight refinement rounds of one stack. Its MORNING QUESTION 18 proposes
freezing that stack until a fast position codec, an entropy reference for values, and a measured T56 + fused-directory
row exist.

## 2. Tasks tried

Sizes are totals at 32/1 / 64/1 / 128/1. Δ is the change against the format named in brackets. "Claim" is the claim
status after the devil's advocate. All 12 tasks passed the gate, ended with job rc 0, round-tripped every term on
every row, and were merged as KEEP.

| id | format | question | prediction | result | claim | one-line reason |
|---|---|---|---|---|---|---|
| 20261215-06 | `pef` | Does the BS1_1 PEF size model hold with real bytes? | model ±0.5 % | 3.345 / 3.152 / 3.002 GB, model + 8 B per term per level | provisional (8 objections, 1 high) | reference row; lab PEF is simplified, not optimal PEF |
| 20261215-07 | `sb_high_nibble` | Does predicting a value's high 4 bits from its superblock max save space? | -105 / -38 / +18 MB vs pef | -105.3 / -38.3 / +18.4 MB, as predicted | provisional (8, 2 high) | beats only raw-byte values; prediction wrong 61-77 % of the time |
| 20261215-08 | `simdbp` | What does Parker's SIMDBP occupy at S/1? | equal to the BS1_1 model | 39.190 / 37.488 / 36.440 GB, equal to the byte | provisional (7, 1 high) | dense rows, not the layout behind Parker's ~5.5-6 GB estimate |
| 20261215-09 | `pef_vpack32` | How much do 32-value max-width chunks save on values? | -150 MB blocks (range -19 to -262) | -139.7 / -132.3 / -127.2 MB vs pef (7.36 bits per value, estimated) | provisional (8, 2 high) | no chunk-offset directory counted |
| 20261215-10 | `pef_vpack32_sbd` | What does deriving superblock positions save? | exact arithmetic | -241.9 / -163.9 / -107.3 MB vs pef_vpack32, equal to the byte | provisional (placeholder: the devil's advocate did not run) | the superblock rank needs a decode of the block positions |
| 20261216-01 | `pef_vpack32_sbd_res` | Do residuals (superblock max minus value) shrink the values? | -142.6 / -86.3 / -30.0 MB | -68.1 / -41.9 / -18.8 MB, about half | provisional (7, 1 high) | one small value under a big max widens its whole chunk |
| 20261216-02 | `t56_bitmap` | How big is Parker's hybrid with a compact directory, as real bytes? | equal to the BS1_2 model | 4.810 / 4.529 / 4.305 GB, equal to the byte | provisional (8, 2 high) | pairs cost 16 bits per posting at about 8 postings per group |
| 20261216-03 | `bic_vpack32_sbd` | What do block positions cost in binary interpolative coding? | 5.3 bits (range 4.5-6.2), blocks -145 MB | 5.04 bits vs 6.07 (estimated), -194.2 MB; 2.769 / 2.662 / 2.574 GB | provisional (7, 3 high) | compared with lab PEF only; no skip directory |
| 20261216-04 | `per_term_min` | Do terms disagree on which format is smallest? | -20 / -10 / -5 MB | -0.49 / -0.15 / -0.03 MB, a tie (**negative**) | provisional (8, 2 high) | BP order makes the gains uniform across terms; combine methods, don't choose between them |
| 20261216-05 | `bic_pfor32_sbd` | How much does patched packing of block values save? | -86.3 MB (range +11 to -180) | -47.0 MB at every S (-0.25 bits per value) | provisional (8, 1 high) | the header byte eats about a third of the gross gain (estimated) |
| 20261216-06 | `bic_pfor32_sbd_dir` | What does a directory that bounds any single read cost? | blocks +16 B per 128-posting block | +195.1 / +193.3 / +191.9 MB (blocks +187.9 MB at every S) | provisional (7, 2 high) | first counted aid on the best; naive raw u32 fields, so an upper bound |
| 20261216-07 | `bic_pfor32_sbd_res` | Residuals under patched chunks? | -75.0 / -46.9 / -22.5 MB | -153.0 / -81.6 / -26.0 MB, beyond the range at 32 and 64 | provisional (8, 1 high) | new smallest bare index; mechanism hypothesised, no histograms |

Every claim is provisional because each review left at least one objection unanswered: a read cost nobody measured, a
split estimated by subtraction, lab PEF used as the only position baseline, or a single dataset in one document order.
The objections and the answers are in `bmc-exp/.orch/<id>/objections.md` and under "Challenges <id>" in the NOTEBOOK
session log.

## 3. Method catalogue changes, and what each format name means

Twelve formats now have measured rows. Random access here means: **for one term, read superblock j's maximum and the
block values inside superblock j's window, touching a bounded number of bytes, without decoding the term from its
start.** In search that is the read a block-max query does for every query term. "Counted" means the bytes of whatever
makes the jump possible are in the total.

| format | the name in plain words | random access to a superblock's window? |
|---|---|---|
| `simdbp` | "SIMD bit packing", Parker's format: each term's row has one value per document (zeros included), cut into groups of 256, each group packed at the bit width of its largest value | **Yes**, counted. One group header, one group unpack. Huge at block size 1 because it stores mostly zeros |
| `pef` | "Partitioned Elias-Fano", the lab's simplified version. Document positions are split into partitions. Each partition stores high bits in a bit vector and low bits at a fixed width. Values are one raw byte each. The superblock level is a second list of the same kind | **Yes**, counted. The partition header arrays (upper bound, rank and offset per partition) sit at the front and can be binary-searched. Values are found by rank |
| `sb_high_nibble` | "superblock high nibble": a nibble is 4 bits. Each value stores its low 4 bits plus a 1-bit flag "my high 4 bits differ from my superblock maximum's". Flagged values store their real high 4 bits in a separate stream | **No.** Positions and low nibbles can be reached as in pef. The correction stream has no rank directory, so finding posting r's correction means counting the flags before r. Not counted |
| `pef_vpack32` | pef positions, but values "packed in chunks of 32": each chunk has a 4-bit width and its 32 values at that width | **No.** To find value r's bit offset you add up the widths of all earlier chunks. No chunk-offset directory |
| `pef_vpack32_sbd` | as above, plus "superblock derived": the superblock level stores only maxima. Which superblocks are occupied follows from the block positions | **No.** Superblock j's maximum sits at j's rank among the occupied superblocks. Getting that rank means decoding the term's block positions up to j |
| `pef_vpack32_sbd_res` | as above, plus "residuals": each value is stored as (superblock max - value) | **No.** Same as above, and a value also needs its superblock maximum first |
| `t56_bitmap` | Parker's "T56" hybrid: a 256-slot group with at most 56 nonzeros is stored as (position, value) byte pairs, otherwise bit-packed. A "bitmap" (one bit per group, with rank samples) plus per-group offsets and kinds finds any group | **Yes**, counted. Bitmap word, rank sample, popcount, offset, payload. Costs 1.6-1.9 GB more than the best |
| `bic_vpack32_sbd` | block positions in "binary interpolative coding" (BIC) in 128-posting blocks: write the middle document in just enough bits for the remaining range, then recurse into each half. Values are vpack32, superblocks derived | **No.** Each block's length varint lets a reader skip blocks one at a time from the start, but there is no directory. Superblock maxima need a full position decode to get the rank |
| `per_term_min` | "per-term minimum": each term is encoded in all 8 formats kept so far, the smallest one is stored, plus a 1-byte tag | **No** in general. Each term gets the access path of the format chosen for it. Its sizes tie with bic_vpack32_sbd, so nearly all bytes are BIC with no directory. Tag counts were not measured |
| `bic_pfor32_sbd` | BIC positions, superblocks derived, block values in "patched frame of reference" (PFOR) in 32-value chunks. Each chunk picks the width that minimises its bytes and stores the values that don't fit as exceptions | **No.** Same as bic_vpack32_sbd, plus a sum over earlier chunk headers to find a chunk |
| `bic_pfor32_sbd_dir` | bic_pfor32_sbd bytes unchanged, plus an appended "directory". Per BIC block 16 B: last document, byte offset, value bit offset, count of occupied superblocks before it. Per term one u32 per 8 superblock-maximum chunks | **Yes**, counted. One binary search, at most one BIC block decode, at most 4 chunk headers and 7 width nibbles. **The directory costs +195.1 / +193.3 / +191.9 MB at 32/64/128** (+7.2 to +7.6 %; blocks +187,852,224 B at every S, about 1.00 bit per posting; superblocks +7.3 / +5.5 / +4.0 MB). Naive raw fields, so this is an upper bound. The read cost is bounded but not measured |
| `bic_pfor32_sbd_res` | bic_pfor32_sbd with residuals (superblock max - value) in the patched chunks | **No.** Needs the same aid. With the -06 directory added the totals would be about 2,763.8 / 2,726.5 / 2,692.6 MB (estimated, not measured) |

Rows **without a directory**: `sb_high_nibble`, `pef_vpack32`, `pef_vpack32_sbd`, `pef_vpack32_sbd_res`,
`bic_vpack32_sbd`, `per_term_min`, `bic_pfor32_sbd`, `bic_pfor32_sbd_res`. These are 8 of the 12, and they include
every row that was "current best" tonight. Their sizes are lower bounds for a usable layout, not usable layouts.

Catalogue status changes tonight, all recorded in NOTEBOOK.md:
- Every BS1_1 / BS1_2 model-only number was downgraded to provisional.
- The old 2.884 GB "superblock high nibble" model row was found to omit the low halves of superblock maxima, and is superseded.
- `pef_vpack32_sbd` lost its "understood" status, because its reviewer never ran.
- 20261216-06's "price of cheap locate" now reads "price of bounded-touch reads".
- `per_term_min` is recorded as a negative result.

## 4. Current best per geometry, against SIMDBP

All sizes are from the frozen `bs1_bench` on bp_spladev3 in BP order. The term dictionary is excluded. All rows are
provisional. "SIMDBP" means the measured dense `simdbp` row (39.190 / 37.488 / 36.440 GB). That is Parker's format laid
out densely at block size 1, **not** the layout behind his ~5.5-6 GB estimate (MORNING QUESTION 9).

| geometry | smallest bare (no random access) | vs SIMDBP | smallest **with random access** | vs SIMDBP | with access vs `pef` |
|---|---|---:|---|---:|---:|
| 32/1 | `bic_pfor32_sbd_res` 2,568,711,311 B | 0.0655 x | `bic_pfor32_sbd_dir` 2,916,895,091 B | 0.0744 x | -427.7 MB (-12.8 %) |
| 64/1 | `bic_pfor32_sbd_res` 2,533,138,152 B | 0.0676 x | `bic_pfor32_sbd_dir` 2,808,095,860 B | 0.0749 x | -344.1 MB (-10.9 %) |
| 128/1 | `bic_pfor32_sbd_res` 2,500,637,523 B | 0.0686 x | `bic_pfor32_sbd_dir` 2,718,507,618 B | 0.0746 x | -283.9 MB (-9.5 %) |

The next formats with random access are `pef` (3.345 / 3.152 / 3.002 GB) and `t56_bitmap` (4.810 / 4.529 / 4.305 GB).
Against the T56 + fdir hybrid model at 64/1 (6.939 GB, BS1_1, model only), the 64/1 bare best is 0.365 x and the 64/1
best with random access is 0.405 x. The 128/8 best, T56 + fdir at 2.644 GB (C2, hp-lab), is unchanged and is the only
row with a latency measurement.

## 5. Morning questions (each with the default already applied)

From NOTEBOOK.md "Open questions". None was answered overnight.

1. **Q8, `pairs` reference row.** program.md asks for `pairs` and `pef` reference rows, but each job runs one format.
   *Default:* `pef` was run as task 06, and `pairs` was skipped because it is a sanity format of about 5 bytes per posting.
2. **Q9, Parker's ~5.5-6 GB at 64/1: which layout does it assume?** *Default:* report "vs dense SIMDBP (measured)" and,
   beside it, "vs T56 + fdir hybrid (model)".
3. **Q10 (step back 2026-12-15), program.md reference table.** (a) Replace the wrong 2.884 GB "superblock high nibble"
   row with the measured 3.114 GB. (b) Add a measured compressed inverted index row (a standard codec on the same CIFF)
   as the second reference next to dense SIMDBP. *Default:* lead with "vs dense SIMDBP", always give "vs pef" beside it,
   treat 2.884 GB as superseded, and quote the ~1.5-2 GB inverted index as unverified.
4. **Q11 (step back 2026-12-16), count access aids.** Any format whose reads need a rank or an offset must count a
   sampled aid in its bytes, or report "bare" and "with aid" totals. *Default:* the "Current best" table carries "no
   access aid counted", and the next task on that stack adds a counted aid. Task 20261216-06 did this once (+193 MB at
   64/1). This report applies the rule in part 4.
5. **Q12, preprint arXiv 2611.28555 is not in the repo.** Could you put a copy, or its key layout, in research/?
   *Default:* family 6 waits.
6. **Q14 (step back 2026-12-16), format-written counters.** Should program.md let a format write its own counters file
   (positions, values, headers, padding), which the frozen bench does not check? *Default:* keep estimating splits by
   subtraction, label them "estimated", and quote only blocks= and superblocks= as measured.
7. **Q18 (step back 2026-12-16, after 12 tasks), breadth rule per stack.** The stack lab PEF → vpack → sbd → res → BIC
   → pfor → dir → pfor res has had eight rounds, while OptPFD, Simple16/8b and VarintG8IU have no block-size-1 row.
   Proposed change: count refinements per stack, and freeze the BIC/PFOR stack until three rows exist:
   (a) a fast block codec for positions, (b) an order-0 entropy coder for values (a lower-bound reference), (c) a
   measured T56 + fused directory row. *Default:* no further refinement of the BIC/PFOR stack until you answer.

Also unresolved: `research/parker_emails.md` is still an empty template, so Parker's wishes are known only from summaries.

## 6. Plan for the next session

These follow step back 4 and the defaults above (Q18 freezes the BIC/PFOR stack):
1. **Block positions in 128-posting OptPFD d-gap blocks** (PISA's `block_optpfor`), with the `bic_pfor32_sbd_res`
   values. This prices BIC's size edge (5.04 bits) against a fast codec. Family 1.
2. **Values in a per-term static canonical Huffman code.** An order-0 entropy reference for every value coder so far.
   It tells whether the 82 MB residual gain came from a good idea or from a weak baseline.
3. **A measured T56 + fused directory row** at 32/64/128/1. This is the layout behind Parker's own 128/8 numbers, and
   it replaces a model number in program.md. Family 4.

Supervised work (not overnight): the query-driven access simulator. Without it, no row here says anything about
speed, and every "with random access" claim is "bounded", not "cheap".

With the orchestrator changes made today (batched planning, smaller planner inputs, a run cap), items 1-3 can be one
planner queue.

## 7. What went wrong

- **Planner usage limit, twice. About 4 of the 6 budget hours were spent waiting.**
  - 22:59: the review of 20261215-10 hit "You've hit your 5-hour limit · resets 12:10am". The orchestrator retried every
    30 min and resumed at 00:29 (1 h 31 min lost).
  - 01:46: the planner task for 20261216-08 hit the limit again, this time with "resets 5:20am", after the budget ended
    at 04:19. There were six attempts until 04:16, then the night stopped (2 h 30 min lost).
  - The morning turn failed twice more (04:16, 04:46), so the fallback report was written at 05:16 (37 min after the budget).
  - What was done: this report, and the orch changes listed in `checkpoints/latest_output.md`: batched planning,
    sonnet for the devil's advocate and step back, coder keeps working while the planner is limited, trimmed inputs,
    and a cap on planner runs.
- **The devil's advocate for 20261215-10 failed (rc 1) and was not recognised as a usage limit.**
  - Its plain-text reply ("You've hit your 5-hour limit · resets 12:10am") did not match the orchestrator's limit
    pattern. The JSON planner logs did match, through other words in them.
  - A placeholder objection was written, so the claim stays provisional. That is correct but avoidable.
  - Fixed today: the limit pattern now also matches "hit your … limit", "resets <time>" and "out of usage".
- **Permission refusals, 26 agent logs.**
  - Planner, review and devil's-advocate turns tried compound shell commands (`cd … && cat …`), which the allow-list
    refuses.
  - Every turn recovered with the Read tool, and no turn failed for this reason, but each refusal costs a planner round trip.
  - Also logged in every agent log: warnings about the wildcard rules in `~/.claude/settings.json`
    (`RUN_TAG=* …` and `Write(...)` deny rules). These are harmless, and not changed (that file is off-limits).
- **Disk and load.** Disk free was 135 GB all night, above the 30 GB floor. load1 was at most 2.17, and MemAvailable
  was 60 GB throughout. There was no busy wait, no job timeout and no guard_changes warning.
- **No failed runs.** All 12 gates passed, all 12 jobs ended with rc 0 (2-12 min, every one under its expected time),
  and all pushes succeeded.
