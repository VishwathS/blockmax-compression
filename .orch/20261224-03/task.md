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

