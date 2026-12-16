# HANDOFF

Three sections. The planner writes only `## Task` and `## Decision`; the coder's report is copied into `## Report`
by the orchestrator (the coder never edits this file). The orchestrator reads the `key: value` lines exactly as
shown, so keep them at the start of a line. When a new task starts, the orchestrator copies this whole file to
`handoffs/<task id>.md` first.

## Task
id: 20261216-06
expected_minutes: 8
hard_limit_minutes: 24
geometry: 32/1,64/1,128/1

Format to register: `bic_pfor32_sbd_dir` (new file `src/bs1/formats/bic_pfor32_sbd_dir.rs`, plus
`pub mod bic_pfor32_sbd_dir;` and an `ALL` entry in `src/bs1/formats/mod.rs`). Job:
`JOB_CMD="bs1_bench --format bic_pfor32_sbd_dir --sb 32,64,128"`, `EXPECTED_MIN=8`.

Plain description. The current smallest format, `bic_pfor32_sbd` (block positions in binary interpolative coding,
128-posting blocks; block values in patched 32-value chunks; superblock positions derived from the block level;
superblock maxima in 32-value max-width chunks), stores no lookup structure. Reading one document's value means
scanning all earlier block headers, and reading one superblock maximum means decoding all of the term's positions to
find that superblock's rank. ONE change: append a counted access directory to each stream, so that any single read
needs one binary search plus a bounded amount of decoding (at most one 128-posting BIC block, at most 4 chunk
header bytes, at most 7 width nibbles). The existing bytes stay a byte-identical prefix, so the size delta is exactly
the price of the directory. This is step back 2026-12-16 (after 9 tasks) "Next tasks" item (2), followed as written;
20261216-05 (patched values, -47 MB) gives no reason to deviate. It answers the default of MORNING QUESTION 11
(count an access aid, report "bare" and "with aid") and serves the goal's second half: which layouts stay cheap to
read. Method family 7 (position sharing) needs this aid to be usable; family 1 (BIC) needs it for skipping.
Known technique: skip pointers / sampled directories over compressed posting blocks (Moffat & Zobel 1996; PISA's
block codecs keep a per-block last document and offset), and sampled rank (Jacobson 1989). Applied by us to the
derived superblock ranks at block size 1.

Exact layout.
Block stream (`blocks`) = `bic_pfor32_sbd`'s block bytes, unchanged, followed by the block directory: for a term with
n > 0 postings, E = ceil(n / 128) entries, one per BIC block i (postings 128i .. min(128i + 127, n - 1)), each four
little-endian u32 fields in this order:
1. `last_doc`: document id of block i's last posting.
2. `pos_off`: byte offset, from the start of `blocks`, of block i's first varint.
3. `val_off`: bit offset, from the start of the value bit stream, of the first bit of value chunk 4i.
4. `sb_rank`: number of occupied superblocks whose index is below (first document of block i) / sb.
The reader finds the directory at `blocks.len() - 16 * E`, with n read from the existing u32 count. No extra header.
For n = 0 write exactly what `bic_pfor32_sbd` writes (no directory).
Superblock stream (`superblocks`) = `bic_pfor32_sbd`'s superblock bytes, unchanged (width nibbles, then the payload
bit stream, written by `pef_vpack32::write_values`), followed by, for a term with m > 0 occupied superblocks and
C = ceil(m / 32) chunks: for k = 1 .. ceil(C / 8) - 1, one little-endian u32 = bit offset in the payload of chunk 8k's
first bit; then one u32 = m. (m is stored so a reader can locate the payload start and the offsets without decoding
positions.) For m = 0 write exactly what `bic_pfor32_sbd` writes.

Decoders must use and check the directory, so the full-data round trip tests it:
- `decode_blocks` decodes block i starting from `pos_off` (not by walking earlier blocks), and checks, for every i,
  that the decoded last document equals `last_doc`, the running value bit offset equals `val_off`, and the running
  count of occupied superblocks equals `sb_rank`. On any mismatch return an empty Vec (fails the round trip).
- `decode_superblocks` reads m from the stored u32 and checks it against the count derived from positions, and checks
  every stored chunk offset against the running offset; on any mismatch return an empty Vec.
- Add two functions in the format file (used by unit tests only, not by the bench): `value_at(docs, sb, enc, doc) ->
  Option<u8>` and `superblock_max_at(docs, sb, enc, j) -> u8` (0 if empty). They may use only the directory, binary
  search on `last_doc`, ONE BIC block decode, at most 4 header bytes, at most 7 width nibbles and one chunk unpack;
  they must never decode the whole term. A superblock can straddle two BIC blocks: the block to decode is the first
  with `last_doc >= j * sb`; its first posting's superblock may equal the previous block's last one, which `sb_rank`
  (defined on the first document) already handles.

1. Question: at block size 1, how many bytes does a directory that bounds the cost of any single read add to the
   smallest format, and is that format still the smallest once the directory is counted?
2. Hypothesis and mechanism: the directory has a fixed 16 bytes per 128 postings (1 bit per posting) at the block
   level, independent of S, plus 4 bytes per 256 superblock maxima and 4 bytes per term at the superblock level.
   Nothing else changes, so the size is pure arithmetic on the entry counts; the information is (a) the exact entry
   count E (blocks delta / 16), (b) a measured "with aid" total for MORNING QUESTION 11, (c) proof by full round
   trip and unit tests that this aid is enough for bounded reads, including superblock reads under derived positions.
3. Prediction (written before the run). Block delta = 16 x E with E between n/128 = 11,726,177 and
   n/128 + 28,638 = 11,754,815, so +187.6 to +188.1 MB, identical at every S and divisible by 16. Superblock delta =
   about m / 256 x 4 B minus per-term rounding plus 4 B per term, with m = 462.3 M / 347.8 M / 254.5 M (estimated from
   earlier rows): +7.2 / +5.4 / +4.0 MB (range +6.5 to +7.4 / +4.8 to +5.6 / +3.4 to +4.2). Totals about
   2,917.0 / 2,808.2 / 2,718.6 MB (+7.2 / +7.4 / +7.6 % vs bic_pfor32_sbd). Expected comparisons at 64/1:
   still about -344 MB vs pef (3,152.3 MB, which has its own partition headers), about -1,721 MB vs t56_bitmap
   (4,529.0 MB, full directory), and about -6 MB vs pef_vpack32_sbd_res (2,814.2 MB, no aid), so "with aid" the best
   gives back nearly everything the last three tasks gained over the residual stack. Derived (arithmetic, labelled
   estimated in the result): one entry per 2 / 4 / 8 BIC blocks would cost about 94 / 47 / 23.5 MB.
4. What changes: only the two appended directories and the decoders that check them. Fixed and byte-identical as a
   prefix: every byte `bic_pfor32_sbd` writes (reuse its code; you may change helper visibility to `pub(super)` or
   move helpers into a shared module, but `bic_pfor32_sbd` and `bic_vpack32_sbd` bytes and tests must not change).
   Also fixed: the benchmark, the CIFF, the interface. Do not compress or sample the directory, remove the now
   redundant varint headers, or change any chunk size in this task (each is a later, separate test).
5. Measurement: the benchmark's results.tsv rows (total_bytes, blocks=, superblocks=, round trip, wall_s).
   Baselines: bic_pfor32_sbd (20261216-05: 2,721,760,495 / 2,614,749,344 / 2,526,618,294 B; blocks= 2,279,086,539;
   superblocks= 442,673,956 / 335,662,805 / 247,531,755), dense simdbp (20261215-08, the ratio for Parker), pef (the
   same-geometry reference), t56_bitmap (20261216-02, the only other row with a full directory). In the report give
   E = (blocks= - 2,279,086,539) / 16 and the superblock delta at each S. decode_proxy_ns is NA: size and correctness
   only; the bounded-read functions show what a read touches, not what it costs.
6. Success: all rows round-trip "yes"; blocks= - 2,279,086,539 is the same at every S, divisible by 16, and inside
   the predicted E range; superblock deltas inside their ranges. Then the result is the "with aid" total for the
   current best. Failure that teaches: a delta not divisible by 16 or different across S (prefix not byte-identical or
   accounting wrong), or a round trip "no" (directory written or read wrong). Stop: if the job fails, times out, or a
   round trip is "no", do not retry tonight; report.
7. Run time: bic_pfor32_sbd's bench took 162.7 s (job 3 min 0 s); writing and checking the directory is cheap next
   to BIC. Plan 8 min, hard limit 24 min. RSS under 100 MB.

Unit tests the coder adds (in the format file): empty term; one posting; exactly 128 postings; 129 postings; 300
consecutive documents; postings at every 37th document; a term whose superblocks straddle BIC block boundaries;
random postings at sb 32, 64, 128 with more than 8 x 32 occupied superblocks (so at least one stored chunk offset).
For each: decode_blocks and decode_superblocks round-trip; the `blocks` prefix equals `bic_pfor32_sbd`'s bytes and the
`superblocks` prefix equals its superblock bytes; length formulas `blocks.len() = base + 16 E` and
`superblocks.len() = base + 4 (ceil(C / 8) - 1) + 4`; `value_at` equals the full decode for every doc in [0, docs)
and `superblock_max_at` for every superblock index. Corruption tests: change one `last_doc`, one `val_off`, one
`sb_rank`, one superblock chunk offset, and the stored m; each must make the matching decoder return a wrong result.

## Report
id: 20261216-05
branch: exp/20261216-05
commit: 8764a1b
format: bic_pfor32_sbd

The format uses binary interpolative coding for positions in groups of 128.
Those positions identify occupied superblocks. Each chunk of 32 block values
stores the low bits together and records the positions and extra bits of
larger values separately. Each group of 32 superblock maxima uses the bit
width of its largest value.

The release test gate passed (`nice -n 10 cargo test --release --offline`).
The job exited with code 0 after 3 min 0 s. The benchmark measured 162.7 s
on bp_spladev3.

| Geometry | Total bytes | Bits per posting | Round trip |
|---|---:|---:|---|
| 32/1 | 2721760495 | 14.5069 | yes |
| 64/1 | 2614749344 | 13.9365 | yes |
| 128/1 | 2526618294 | 13.4668 | yes |

128/1 was smallest. All savings came from the superblock data.
Block data stayed at 2279086539 bytes across all three runs.
No round-trip failures or unfinished checks.

## Decision
id: 20261216-05
decision: KEEP
reason: gate PASS, job rc 0, all rows round-trip yes, superblocks= equal baseline, hard bound holds; block values -47.0 MB vs bic_vpack32_sbd (half the predicted 86 MB), new smallest at every geometry, size only
claim: provisional
