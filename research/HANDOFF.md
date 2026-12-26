# HANDOFF

Three sections, written by the orchestrator (orch/run_night.sh) and the planner. `## Queue` holds up to
3 task blocks, each headed `### Task <id>`, written by the planner in one task turn and run in order by the
coder. The coder's reports are copied into `## Reports` (`### Report <id>`) by the orchestrator. In one review turn
the planner writes one `### Decision <id>` block per reviewed task into `## Decisions`. The orchestrator reads the
`key: value` lines exactly as shown, so keep them at the start of a line. Before a new queue is written, the
orchestrator copies this whole file to `handoffs/<id>.md` for every task of the old queue.

## Queue

### Task 20261226-12
id: 20261226-12
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format name to register: `mask_tree_nibbles`. Job: `bs1_bench --format mask_tree_nibbles --sb 32,64,128`, then the timing replay at 64/1.

1. Question: how small and how fast is an index whose positions, at both levels, are one tree of bit masks, with no superblock
   numbers, no document counts and no lists of positions?
2. Hypothesis and mechanism. A mask byte says which of 8 children are occupied, and only occupied children are stored. The number of set
   bits gives every count, so counts are free. At 64/1 a superblock costs 1 root byte plus 1 byte per occupied run of 8 documents.
   `sb_containers` pays 1 count byte plus min(k, 8) bytes for k documents. The tree is never larger there, because k documents occupy at most
   min(k, 8) runs, and it is smaller whenever two documents share a run, which BP order makes common.
   The number of occupied 8-document runs is known: 769,455,187 (NOTES.md, nonzeros of the 8-document grid, same data).
3. Prediction.
   - Root and leaf masks at 64/1: 347,872,002 + 769,455,187 = 1,117,327,189 B (arithmetic from measured counts, should match to the byte),
     against 1,323.6 MB for containers plus counts today: -206 MB.
   - The superblock tree, chunk entries and the 2-byte field: about 221 MB against 283 MB today (ESTIMATED by extrapolating how occupancy falls
     as blocks grow; the weakest part of the prediction).
   - Total 64/1: 2.82 GB (range 2.77 to 2.88), 0.075 x dense SIMDBP, -8.7 % vs `sb_containers_nibbles_implied` (3,085,265,915 B).
     32/1: 2.86 GB (2.79 to 2.94). 128/1: 2.88 GB (2.84 to 2.94); there the root is 2 bytes and the document masks save nothing (+7 MB).
   - Replay 64/1: A median 500 us = 1.18 x dense SIMDBP (range 410 to 680), C 255 us = 0.98 x (215 to 340). Entering a chunk is the risk:
     counts must be computed from masks, for up to 512 superblocks. ESTIMATED, not derived from a measurement of this layout.
4. What changes and what stays fixed. New: the position structure of both levels. Fixed: maxima are plain bytes; values are coded exactly as in
   `sb_containers_nibbles_implied` (low 4 bits at a fixed place, high bits at the width of the maximum's high half, no value stored for a
   superblock with one document). So the byte difference to that format is positions and metadata only. Layout, little-endian, an empty
   term is 0 bytes at both levels:
   - A chunk is 512 consecutive superblocks (8 x 8 x 8). Only occupied chunks are stored.
   - `superblocks`: u16 number of chunks; per chunk an 11-byte entry: u16 chunk number, u8 top mask (which of its 8 groups of 64 superblocks are
     occupied), u32 offset of its body in `superblocks`, u32 offset of its body in `blocks`. Body: one mask byte per occupied
     group of 64 (which of its 8 groups of 8 are occupied), then one mask byte per occupied group of 8 (which superblocks are
     occupied), then the n maxima. n is the number of set bits in the last masks and is not stored.
   - `blocks`, one body per chunk: u16 length in bytes of the low halves; then n root masks (S/8 bits each: which runs of 8 documents are
     occupied; 4 bits at S=32, packed two per byte and padded per chunk; 1 byte at S=64; 2 bytes at S=128); then one leaf mask byte per
     occupied run, in document order; then the low halves; then the stream of high halves.
   Allowed: moving fields if a reader needs it, as long as every byte is counted and the report says what moved. No extra sampled counts in
   this task: if entering a chunk is slow, report it, and a later task can price them.
   How the two reads work:
   - All superblock maxima: walk the entries, expand the three mask levels to superblock numbers (a 256-entry table or BMI2), pair them with
     the maxima. Never touches `blocks`.
   - One superblock: binary search the entry, test the three masks, rank = set bits before it. In `blocks`, the first leaf of the superblock
     is the sum of set bits of the earlier roots. The value position needs the document counts of the earlier superblocks of the chunk (set bits of
     their leaves, skipping those with one document) and, for the high halves, count x width. Compute these prefix sums once when a chunk
     is entered and keep them in the cursor, as the `sb_containers_nibbles_implied` reader does with its counts. Expanding root and leaves into a
     64-bit bitmap (byte shuffle or BMI2) lets that reader's value code be reused.
   Write an AVX2/BMI2 path and a scalar fallback, and test both against the full decode. If time runs short, tune chunk entry first.
5. Measurement and baseline: exact bytes and round trip on all terms at 32/1, 64/1, 128/1; replay medians and p99 at 64/1, A and C (lab replay,
   kept terms only). Compare with dense SIMDBP (37.488 GB; 425.3 / 260.3 us), with `sb_containers_nibbles_implied` (3,344,233,318 / 3,085,265,915 /
   2,903,358,809 B; 397.27 / 210.54 us) and, for size only, `bic_pfor32_sbp_res_dir` (2,863,819,563 B at 64/1). Unit tests must include: one document in a
   term; one per superblock; full runs; a full chunk of 512 superblocks at S=128; chunk borders; maxima below 16 and of 255. Report the
   bytes of root and leaf masks if a test or cheap arithmetic gives them, labelled as such.
6. Criteria. Success: round trip, below 3.024 GB at 64/1 (2 % under the best that fits) and at most 1.10 x at A and C. Partial: below 3.024 GB but slower
   than 1.10 x; then the report says how the time splits into maxima and superblock reads. Failure: 64/1 at or above 3.085 GB, which would mean
   the tree's upper levels cost far more than estimated. Stop: a failing round trip that is not fixed within the task, or the hard limit.
7. Run time: 10 minutes expected for the job (size about 2 to 4, replay 1 to 3), hard limit 30.

### Task 20261226-13
id: 20261226-13
expected_minutes: 12
hard_limit_minutes: 36
geometry: 32/1,64/1,128/1

Format name to register: `min_nibbles_pfor`. Job: `bs1_bench --format min_nibbles_pfor --sb 32,64,128`, then the timing replay at 64/1.

1. Question: does choosing the smaller of two searchable layouts for each term save space, or is one of them better for nearly every term?
2. Hypothesis and mechanism. The candidates are `sb_containers_nibbles_implied` (positions in lists or bitmaps per superblock) and `pfor128_skip`
   (patched blocks of 128 postings with skip entries). They code positions differently: containers pay about 2 bytes for a lone document, while
   packed gaps adapt to the distance between documents; in crowded lists a bitmap should win. So the winner may change with list density. The earlier
   choice row (`per_term_min`, 20261216-04) saved under 0.02 %, but there one candidate was the smallest nearly everywhere, and that winner was
   not searchable. Here the totals are 5 % apart at 64/1 and both can serve both reads.
3. Prediction. 64/1: 3.00 GB (range 2.90 to 3.08), 0.080 x dense SIMDBP, about -3 % vs `sb_containers_nibbles_implied`. 32/1: 3.23 GB (3.10 to
   3.34). 128/1: 2.84 GB (2.75 to 2.90). The split between terms is unknown, so these are guesses inside one hard bound: the total cannot
   exceed the smaller candidate by more than the tags (28,638 B). Replay 64/1: A median 520 us = 1.22 x dense SIMDBP (range 400 to 780), C 250 us =
   0.96 x (212 to 330): the more query traffic goes to `pfor128_skip` terms, the closer it gets to that row's 787 / 330 us.
4. What changes and what stays fixed. Each nonempty term is encoded with both formats at the given S, and the one with fewer total bytes (blocks plus
   superblocks) is stored unchanged. A tie goes to `sb_containers_nibbles_implied`. One tag byte per nonempty term, at the start of `superblocks` and
   counted there, says which. An empty term stays 0 bytes. Both inner formats and their bytes are unchanged; the choice ignores query traffic and
   list length. Follow `mix1_t56_sbc` for the tag, for the inner offsets behind the tag, and for the reader.
   How the two reads work: read the tag, then hand the rest of the term's bytes to the existing reader of that format.
   - All superblock maxima: from the superblock level alone, with either inner reader.
   - One superblock: through the inner format's own counted directory, without decoding the term from its start.
   Call the existing readers; do not copy or retune them. The frozen reader files stay as they are; if something in them is private, copy only what is
   needed into the new reader file and say so in the report.
5. Measurement and baseline: exact bytes and round trip on all terms at 32/1, 64/1, 128/1; replay medians and p99 at 64/1, A and C (lab replay, kept
   terms only). Compare with dense SIMDBP (37.488 GB; 425.3 / 260.3 us), `sb_containers_nibbles_implied` (3,344,233,318 / 3,085,265,915 / 2,903,358,809 B;
   397.27 / 210.54 us) and `pfor128_skip` (3,530,650,162 / 3,248,837,563 / 3,045,227,294 B; 786.97 / 330.05 us). Unit tests: a list where each side wins, a tie,
   an empty term, and both readers on both sides. For the test lists, give in the report the length and density at which the winner
   changes, labelled synthetic. Do not change the bench to count tags.
6. Criteria. Success: round trip, at least 2 % (61.7 MB) under `sb_containers_nibbles_implied` at 64/1, and at most 1.10 x at A and C. Partial: the
   2 % is reached but the time is not; the next step would then be to limit the choice to rarely queried terms. Negative result: under 2 %, which means
   one layout is right for nearly all bytes and choosing per term is closed for this pair. Stop: a total above the smaller candidate plus 28,638 B at
   any geometry is a bug, fix it before reporting; otherwise the hard limit.
7. Run time: 12 minutes expected for the job (every term is encoded twice), hard limit 36.

## Reports

### Report 20261226-12
id: 20261226-12
branch: exp/20261226-12
commit: 79b17fd
format: mask_tree_nibbles

**Result: "partial" by the task's criteria.** 64/1 is below 3.024 GB and round trips, but the replay is slower than 1.10 x dense SIMDBP at both A and C.

##### What it stores
- Positions at both levels are one tree of 8-way bit masks; only occupied children are stored. No superblock numbers, document counts or position lists.
- `superblocks`: per occupied chunk of 512 superblocks, an 11-byte entry (chunk number, top mask, two offsets), two mask levels, then the maxima as plain bytes.
- `blocks`: per chunk, a 2-byte length, one root mask per superblock, one leaf mask per occupied run of 8 documents, the low 4 bits of the values, then the high bits at the width of the superblock's maximum. A superblock with one document stores no value (it is the maximum).

##### Tests and job
- Gate: PASS (0 failures; 1 opt-in stress test ignored). It skips the reader tests, which ran separately and also passed (64 lib, 8 `access`, 2 `access_timed`; `20261226-12.readers.log`).
- Job: DONE, rc 0, 7 min 0 s. Size step 317.2 s, timing step 53 s.

##### Size (summary.json; 1,500,950,638 postings)
| geometry | total bytes | blocks | superblocks | bits/posting | round trip | vs `sb_containers_nibbles_implied` |
|---|---|---|---|---|---|---|
| 32/1 | 2,881,354,759 | 2,066,874,546 | 814,480,213 | 15.3575 | yes, 0 failures | -13.8 % |
| 64/1 | 2,828,507,763 | 2,258,281,557 | 570,226,206 | 15.0758 | yes, 0 failures | -8.3 % |
| 128/1 | 2,880,282,618 | 2,488,727,279 | 391,555,339 | 15.3518 | yes, 0 failures | -0.8 % |

##### Replay time at 64/1 (lab replay, kept terms only; answer hashes correct)
| config | median us | p99 us | ns/number | x dense SIMDBP | within +10 % | maxima us | superblock reads us |
|---|---|---|---|---|---|---|---|
| A | 553.86 | 1104.48 | 0.391 | 1.302 | no | 112.55 | 440.25 |
| C | 298.82 | 601.60 | 0.282 | 1.148 | no | 112.09 | 185.15 |

##### How the readers find their bytes
- All maxima: walk the chunk entries, expand the masks to superblock numbers, pair them with the maxima that follow; never touches `blocks`.
- One superblock: binary search the chunk entry, test its bit, then sum leaves, stored values and high bits over the occupied superblocks before it (running sums kept in the cursor).

##### Surprises and open points
- Sizes and medians are all inside the predicted ranges. Superblock level minus maxima at 64/1 is 222.4 MB (arithmetic; about 221 MB predicted). At 64/1 it is also 1.2 % smaller than `bic_pfor32_sbp_res_dir`.
- Against `sb_containers_nibbles_implied` (timed in an earlier run: 397.27 / 210.54 us) it is 1.39 x at A and 1.42 x at C. Superblock reads add most: +131 us at A, +62 us at C; maxima add about 25 us at each.
- Likely cause, not profiled: the running-sum loop takes one scalar step per occupied superblock skipped. Sampled counts were out of scope and could be priced in a later task.
- Differs from the task: sums advance to the superblock being read instead of being computed for the whole chunk on entry. No fields moved.
- Root and leaf mask bytes at 64/1 (1,117,327,189 B) are the task's arithmetic, not measured separately on the real data.

### Report 20261226-13
id: 20261226-13
branch: exp/20261226-13
commit: e51e617
format: min_nibbles_pfor

**Result: negative by the task's criteria.** Choosing per term saves 0.10 % at 64/1 (2 % was needed). Both replay times are within +10 %.

**What it stores.** Each nonempty term is encoded as `sb_containers_nibbles_implied` (documents in lists or bitmaps per superblock) and as `pfor128_skip` (patched blocks of 128 postings with skip entries). The one with fewer bytes over both levels is kept unchanged, plus one tag byte (0 or 1). A tie goes to the containers; an empty term takes 0 bytes.

**Tests.** Main gate PASS (fmt, clippy, tests). It skips the reader tests, which ran separately and passed: 60 library, 8 `access`, 2 `access_timed`. The format has 5 tests (winner by density, winner by length, tie, empty term, bad tag) and its readers 2 (both sides forced on simple and edge-case lists).

**Job.** DONE, rc 0, 5 min 0 s (12 expected). All 28,638 terms, 1,500,950,638 postings; timing step ok.

| geometry | total bytes | bits/posting | round trip | saved vs `sb_containers_nibbles_implied` |
|---|---|---|---|---|
| 32/1 | 3,341,751,691 | 17.8114 | yes, 0 failures | 2,481,627 B (0.07 %) |
| 64/1 | 3,082,172,561 | 16.4278 | yes, 0 failures | 3,093,354 B (0.10 %) |
| 128/1 | 2,900,434,981 | 15.4592 | yes, 0 failures | 2,923,828 B (0.10 %) |

**Replay at 64/1 (lab replay, kept terms only), 6,980 queries**

| config | median us | p99 us | ns per decoded number | x dense SIMDBP | within +10 % | median of `sb_containers_nibbles_implied` |
|---|---|---|---|---|---|---|
| A | 423.79 | 880.34 | 0.302 | 0.996 | yes | 397.27 (this is 6.7 % slower) |
| C | 216.78 | 451.42 | 0.209 | 0.833 | yes | 210.54 (this is 3.0 % slower) |

**How the readers find their bytes**
- All superblock maxima: read the tag (last byte of `superblocks`), then that side's reader walks the chunk entries, superblock numbers and maxima in `superblocks` only.
- One superblock: read the tag once per term, then containers go through the chunk entry and stored counts to the body in `blocks`; pfor goes through the chunk entry and skip entries to its 128-posting block, decoded whole and kept for later reads.

**Where the winner changes (synthetic random lists, values 1 to 255; not real data)**
- Long lists over 1,048,576 documents, same winner at sb 32, 64 and 128: pfor at one posting per 1, 4, 16 and 64 documents on average; containers at one per 2, 256 and 1,024.
- Short lists at sb 64: the change is at 23 to 25 postings (one per 8 documents) and at 48 postings (one per 64).

**Surprises and open points**
- The saving is far below the predicted 3 %, and all three totals are just above the predicted ranges. They respect the hard bound (smaller candidate plus 28,638 B).
- Not measured: how many terms, postings or query reads go to each side. The bench does not count tags (as the task asked), so the cause of the small saving is not shown directly.
- Deviation: the task said both "tag at the start" and "follow `mix1_t56_sbc`", which has it at the end. It is at the end, so stored offsets and the existing readers work unchanged. The size is the same.
- The baseline sizes and times are the task's figures, not rerun in this job. No existing reader was copied or changed.

## Decisions

### Decision 20261226-12
id: 20261226-12
decision: KEEP
reason: round trip yes on all rows, timing ok; 2.829 GB at 64/1 (-8.3 % vs the best that fits), A 553.86 us = 1.302 x dense SIMDBP (misses), C 298.82 us = 1.148 x (borderline), lab replay, kept terms only
claim: provisional

### Decision 20261226-13
id: 20261226-13
decision: KEEP
reason: round trip yes on all rows, timing ok; 3.082 GB at 64/1, only 0.10 % under the containers alone (negative result), A 423.79 us = 0.996 x dense SIMDBP, C 216.78 us = 0.833 x (fits), lab replay, kept terms only
claim: provisional
