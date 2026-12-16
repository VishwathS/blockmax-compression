# HANDOFF

Three sections. The planner writes only `## Task` and `## Decision`; the coder's report is copied into `## Report`
by the orchestrator (the coder never edits this file). The orchestrator reads the `key: value` lines exactly as
shown, so keep them at the start of a line. When a new task starts, the orchestrator copies this whole file to
`handoffs/<task id>.md` first.

## Task
id: 20261216-03
expected_minutes: 12
hard_limit_minutes: 36
geometry: 32/1,64/1,128/1

Format to register: `bic_vpack32_sbd` (new file `src/bs1/formats/bic_vpack32_sbd.rs`, plus `pub mod bic_vpack32_sbd;`
and an `ALL` entry in `src/bs1/formats/mod.rs`). Job: `JOB_CMD="bs1_bench --format bic_vpack32_sbd --sb 32,64,128"`,
`EXPECTED_MIN=12`.

Plain description. Same as `pef_vpack32_sbd` (20261215-10) except for ONE thing: the document positions of the block
level are coded with binary interpolative coding (BIC, Moffat & Stuiver 2000) in blocks of 128 postings, instead of
lab Partitioned Elias-Fano. BIC codes a sorted list by first writing its middle element, using only as many bits as
the range still possible for it needs, then recursing into the left and right halves with the narrowed ranges. When
documents are clustered (BP order puts documents of one topic next to each other), the ranges collapse and runs of
consecutive documents cost 0 bits. Values (32-value chunks, 4-bit width each) and the superblock level (maxima only,
occupied superblocks derived from the block positions) are reused unchanged from `pef_vpack32` /
`pef_vpack32_sbd` (call `pef_vpack32::write_values` and `pef_vpack32::read_values`; do not copy or change them).
Method family 1 (posting-list codecs beyond pef), applied to the block-level positions: step back 2026-12-16 "Next
tasks" item (2) ("a different position coder for the block level, the untouched 40 %"). Deviation, stated: item (2)
named dense/sparse chunks in the spirit of arXiv 2611.28555, but the preprint's text is not in the repo, and lab PEF
already picks bitvector (dense) or Elias-Fano (sparse) per partition, so a home-made dense/sparse coder would mostly
repeat PEF. BIC is the strongest known coder for clustered lists and a clean answer to "can positions go well below
6.07 bits". Family 6 waits for the preprint text (morning question 12).

Layout of `blocks` (all integers little-endian):
- u32 posting count n. If n = 0, nothing else follows (and `write_values` writes nothing).
- then per block b of the postings, in order (block size 128; the last block holds n - 128 x (blocks - 1)):
  - varint (LEB128, 7 bits per byte) of `last_b - lo_b`, where `last_b` is the block's last document and `lo_b` is
    the previous block's last document + 1 (`lo_b` = 0 for the first block);
  - varint of the block's payload length in bytes;
  - payload: the first c - 1 documents of the block (c = its count) coded by BIC over the closed range
    [lo_b, last_b - 1], bits written least-significant first, padded with zeros to a whole byte.
- then the values: exactly `pef_vpack32::write_values(postings, &mut out)`.
BIC rule (fixed, do not tune): encode(list, lo, hi): if list is empty, return. m = len / 2, x = list[m];
low = lo + m, high = hi - (len - 1 - m); r = high - low + 1; write x - low in ceil(log2(r)) bits (0 bits when
r = 1); then encode(list[..m], lo, x - 1) and encode(list[m+1..], x + 1, hi). Plain fixed-width codes, not
truncated or centered minimal binary (that is a later variant). The payload-length varint is the skip aid: it lets a
reader jump to any block by summing headers, without decoding other payloads; it is counted in the bytes.
`superblocks` = `pef_vpack32::write_values(&superblock_maxima(postings, sb), &mut out)`, as in `pef_vpack32_sbd`.
`decode_superblocks` decodes the BIC positions from `enc.blocks`, maps doc -> doc / sb, dedups, then `read_values`.

1. Question: how many bits per posting do the block-level document positions cost under block-wise binary
   interpolative coding, against 6.07 bits for lab PEF, at 32/1, 64/1 and 128/1?
2. Hypothesis and mechanism: BP order clusters a term's documents. PEF exploits that only per partition (one
   encoding per 32-1024 postings, 13 bytes of header each, and the EF part pays at least 2 bits per posting plus the
   low bits), while BIC adapts at every element: inside a dense run the remaining range equals the number of
   elements and costs 0 bits. In published comparisons on clustered docid orders BIC is the smallest common codec,
   roughly 10-20 % below PEF (Pibiri & Venturini 2021 survey). Our lab PEF is also simplified (32-element grain,
   13-byte partition headers), which should widen the gap. Costs against BIC here: plain ceil(log2 r) codes waste
   about 0.2-0.4 bits per element against minimal binary, and each 128-block pays about 3 header bytes (about 0.19
   bits per posting) plus up to 7 padding bits.
3. Prediction (written before the run):
   - positions 5.3 bits per posting (range 4.5-6.2), i.e. 1,500,950,638 x 5.3 / 8 = 994 MB (range 844-1,163 MB)
     against 1,139.5 MB (pef_vpack32_sbd blocks 2,520,359,237 minus its values part, by subtraction, see 5).
   - blocks = 1,380,885,514 + 994 MB = about 2,375 MB at every geometry (identical across S: positions and values do
     not depend on S); -145 MB vs pef_vpack32_sbd (range -295 to +24).
   - superblocks EXACTLY equal to pef_vpack32_sbd: 442,673,956 / 335,662,805 / 247,531,755 B (same bytes; only the
     positions they are derived from are coded differently).
   - totals about 2,818 / 2,711 / 2,623 MB at 32 / 64 / 128 (range ±150 MB), vs dense SIMDBP (measured
     39.190 / 37.488 / 36.440 GB) about 0.072 x; vs current smallest pef_vpack32_sbd_res (2,895 / 2,814 / 2,749 MB)
     about -77 / -103 / -126 MB if the central prediction holds.
4. What changes: only the coding of the block-level document positions (lab PEF -> BIC in 128-posting blocks with a
   varint skip header). Fixed: the value coding (32-value chunks, 4-bit width), the superblock level (maxima only,
   positions derived), plain values (no residuals: the baseline is `pef_vpack32_sbd`, so blocks= minus 1,380,885,514
   is the position cost directly), the benchmark, the CIFF, the interface, every other format. Do not tune the block
   size or the code (minimal binary) in this task.
5. Measurement: the benchmark's results.tsv rows (total_bytes, blocks=, superblocks=, bits_per_posting, round trip,
   wall_s). Position bits = (blocks - 1,380,885,514) x 8 / 1,500,950,638, where 1,380,885,514 = pef_vpack32_sbd
   blocks 2,520,359,237 minus pef positions 1,139,473,723 (pef blocks 2,640,424,361 minus one value byte per
   posting); this assumes the values part equals pef_vpack32_sbd's, which holds because `write_values` is reused.
   Baselines: pef_vpack32_sbd (20261215-10, same layout with PEF positions), pef (20261215-06), dense simdbp
   (20261215-08, the ratio for Parker), current smallest pef_vpack32_sbd_res (20261216-01). decode_proxy_ns is NA:
   size and correctness only. In the report, if cheap (unit test or a short loop over a few real-sized random
   terms), say how many bytes the 128-block headers take on the real data; otherwise say "not available".
6. Success: all rows round-trip "yes", blocks= identical at the three geometries, superblocks= equal to
   pef_vpack32_sbd's to the byte. Useful whatever it shows: position bits below about 5.6 mean the 40 % of the
   index held by positions has real room left (next: separate how much is PEF's header overhead and how much is
   clustering); above 6.07 means lab PEF is already near what known codecs get, and the remaining bytes are in the
   values. Failure that teaches: superblocks= different from pef_vpack32_sbd means the derived positions are wrong
   or extra bytes leaked. Stop: if the job fails, times out, or a round trip is "no", do not retry tonight; report.
7. Run time: pef_vpack32_sbd took 141.3 s for all three geometries. BIC decoding is recursive and slower per
   posting than PEF, and decode_superblocks decodes positions again, so plan 12 min, hard limit 36 min. Memory under
   100 MB RSS.

Unit tests the coder adds (in the format file): empty term; one posting at doc 0; one at docs - 1; exactly 127, 128,
129, 256 and 257 postings (block boundaries); a run of 300 consecutive documents (payload must be 0 bytes for full
blocks: check it); postings at every 37th document and at random documents at sb 32, 64, 128 (round trip and
superblocks equal to `pef_vpack32_sbd`'s bytes); the values part (bytes after the position section) equal to
`pef_vpack32_sbd`'s values part for the same term; a hand-checked BIC example (for example docs {3, 4, 9} in range
[0, 9]: write the expected bits in the test); flipping one payload bit changes the decoded positions.

## Report
id: 20261216-03
branch: exp/20261216-03
commit: 8b5487d
format: bic_vpack32_sbd

The format encodes positions in skippable blocks of up to 128 postings using binary interpolative coding.
The decoder infers which superblocks are occupied from those positions.
Posting values and occupied superblock maxima are each packed in groups of up to 32.

The orchestrator's `nice -n 10 cargo test --release --offline` gate passed with 224 tests passed, 0 failed and 1 ignored.
The job finished in 3 min 0 s with exit code 0. The benchmark itself took 153.2 s on bp_spladev3.

| Geometry | Total bytes | Bits per posting | Round trip |
|---|---:|---:|---|
| 32/1 | 2768786378 | 14.7575 | yes |
| 64/1 | 2661775227 | 14.1871 | yes |
| 128/1 | 2573644177 | 13.7174 | yes |

128/1 was smallest. All savings came from superblock storage because block storage stayed at 2326112422 bytes across all three geometries.
No benchmark failures or unfinished runs.

## Decision
id: 20261216-03
decision: KEEP
reason: gate PASS, job rc 0, all rows round-trip yes, superblocks equal pef_vpack32_sbd to the byte; positions 5.04 vs 6.07 bits (lab PEF), new smallest at every geometry, size only, no directory counted
claim: provisional
