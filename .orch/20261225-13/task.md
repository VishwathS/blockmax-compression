id: 20261225-13
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1
Format name to register: `sb_containers_packed` (job: `bs1_bench --format sb_containers_packed --sb 32,64,128`).

1. Question: how many bytes does packing the values inside `sb_containers` save, and how much slower does a one-superblock read get?
2. Hypothesis and mechanism: values are 1,501 MB of the 3,456 MB at 64/1, one plain byte each. A superblock's maximum is already
   stored, and no value in that superblock is larger, so bits(maximum) is a valid width for all its values and needs no width
   field. One large value then widens only its own superblock, not a run of 32 postings.
3. Prediction (the average width is an ESTIMATE from the value histogram and the 7.36 bits of 32-value chunks): about 6.9 bits
   per value (6.6 to 7.2), so -206 MB at 64/1 (-150 to -263). Totals about 3,249 MB at 64/1 (3,193 to 3,306), 3,570 MB at 32/1
   (3,510 to 3,630) and 3,020 MB at 128/1 (2,960 to 3,075). Time: maxima unchanged at 323 us; one-superblock reads at A from about
   372 to 430 us (390 to 480). Total A about 755 us = 1.77 x SIMDBP, C about 495 us = 1.90 x. A miss in total is expected, because the
   slow maxima pass is kept on purpose; the document part is what this task measures.
4. What changes: only the values part of each chunk body in `blocks`. It becomes one bit stream per chunk: for each occupied superblock in
   order, its k values at width 8 - leading_zeros(maximum as u8), least significant bit first, with no padding between superblocks,
   rounded up to a whole byte at the end of the chunk. Fixed: containers, counts, numbers, maxima, the 11-byte entries,
   and the maxima reader (reuse or copy the scalar one, do not tune it).
   How the reads find their bytes:
   - All maxima: exactly as in `sb_containers`, from the superblock level alone.
   - One superblock: find the chunk entry and load the chunk once. Counts give each container's place, and counts times widths
     (from the chunk's maxima) summed over earlier superblocks give each value run's start bit. Then read one container and k values
     at that width. `timed::load` at the start byte plus a shift gives at least 57 usable bits, so 7 values fit in one load
     (8 when the width is at most 7). `pdep` is optional, with run-time detection and a fallback.
   In the counting reader, the chunk's maxima are now also read when a chunk is loaded: count those bytes and items, and keep the
   counting and timed tallies equal. Unit tests: maxima 1, 127, 128 and 255; superblocks with 1 posting and with all S postings; runs that
   straddle bytes; the last run at the very end of the level; chunks of 31, 32 and 256 superblocks.
5. Measurement: bytes per level at all three geometries and the round trip; replay at 64/1, A and C, with maxima_median_us and
   superblock_median_us apart. Compare with SIMDBP, with `sb_containers` (3,801,040,943 / 3,455,593,380 / 3,199,697,065 B), and with
   pef (3.152 GB, 915 / 559 us) as the next smaller timed layout. superblocks= must equal the `sb_containers` row to the byte.
   In the report, derive bits per value from the drop in blocks= (exact up to the per-chunk rounding).
6. Success: at least 100 MB saved at 64/1 with superblock_median_us at A at most 410 us (about +10 %). Then packed values are worth
   joining with a fast maxima pass in a later task. Failure: under 69 MB saved (2 %), or more than 25 % slower document reads. In between: record
   the price in us per 100 MB. Stop: if superblocks= differs from `sb_containers`, it is a bug.
7. Run time: `mix1_t56_sbc` and `t56sb_containers` took 137 and 154 s for three geometries, plus 1 to 3 minutes of replay; plan 10, hard limit 30.

