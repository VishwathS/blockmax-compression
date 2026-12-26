id: 20261226-11
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format name to register: `qmx_pfor128_skip`. Job: `bs1_bench --format qmx_pfor128_skip --sb 32,64,128`, then the replay at 64/1.

1. Question: what do size and replay time become if the document gaps of our inverted index with skip entries are stored in a QMX-style code?
2. Hypothesis and mechanism: QMX (Trotman 2014) packs as many numbers as fit into each 128-bit or 256-bit word, all at one width, and keeps the
   widths in separate selector bytes with a repeat count. The width adapts every 4 to 128 gaps, and a word is unpacked with a few vector
   instructions. It should decode faster than Simple16, but one large gap widens a whole word and there are no exceptions, so it should be larger.
   Parker named it by email and again in the meeting of 2026-11-12; it has no row at any geometry.
   Only the gaps use it, so the gap codec is the only thing compared; the values keep the patched packing.
3. Prediction (ESTIMATED): 64/1 about 3.53 GB (range 3.36 to 3.71), against 3.249 for `pfor128_skip`. blocks= about 2.90 GB (2.73 to 3.08): gaps
   with selectors 1.42 GB (1.25 to 1.60; the patched gaps are about 1.13), values about 1.37 GB, skip entries 0.106 GB. superblocks= 0.631 GB.
   32/1 about 3.81 GB, 128/1 about 3.33 GB.
   Replay: A median about 800 us = 1.88 x dense SIMDBP (range 680 to 1,000), C about 335 us = 1.29 x (280 to 420). Expected to miss, because a
   read still decodes a whole block of 128 for a few postings.
4. What changes, against `pfor128_skip`: only the gap part of each payload, its place (after the values), and the skip entry loses the byte that
   held the gap width. This task does not depend on 20261226-10, whose code is not on this branch.
   Superblock level: byte for byte that of `pfor128_skip` (use `encode_superblocks` of `bp128_skip.rs`).
   Document level (`blocks`), per term, empty term = 0 bytes:
   - u32 number of postings, then one 9-byte skip entry per block of 128: u32 last document, u32 offset of the block's payload, u8 for the values
     (width and exception bit, as in `pfor128_skip`);
   - one payload per block: the value part exactly as `push_part` of `pfor128_skip.rs` writes it, then the selector bytes, then the words. The items
     are the gaps minus 1, counted as in `pfor128_skip`.
   Words, as width x items. 16 bytes: 1x128, 2x64, 3x40, 4x32, 5x24, 6x20, 8x16, 10x12, 16x8, 32x4; item i sits in 32-bit lane i mod 4 at bit
   (i div 4) x width. 32 bytes: 7x36, 9x28, 12x20, 21x12; item i sits in 64-bit lane i mod 4 at bit (i div 4) x width. Width 0 has no word
   and means that all remaining items of the block are 0. These are 15 cases, so the case fits in 4 bits.
   A selector byte is the case in the high 4 bits and (number of consecutive words of that case - 1) in the low 4 bits.
   Encoder, greedy: at each position take the smallest width at which the next items all fit, as many as the word holds or as many as are left in
   the block. Missing items of the last word are 0, and the trailing zero bytes of a block's last word are not stored.
   Decoder: walk the selectors, adding up items, until the block's length is reached; that gives the number of selector bytes and so where the
   words start. The last word ends where the payload ends (the next entry's offset, or the end of the level). Copy it into a zeroed 32-byte
   buffer first, because the bytes after it belong to something else.
   The two reads:
   - All superblock maxima: the superblock level only, as the `pfor128_skip` readers do it (`Timed::maxima` of `readers/sb_containers_simd.rs`;
     `sb_containers::Reader.read_maxima` for the counting reader).
   - One superblock: as in the `pfor128_skip` readers. Binary search for the chunk entry, test the superblock's bit, search the skip entries from
     the entry's posting block, decode that block (patched values, QMX-style gaps, then the running sum), keep it in the State, and go on to the
     next block only while the superblock may continue.
   Timed reader: per word, shift and mask the whole vector once per row of 4 items (SSE2 for 16-byte words, AVX2 for 32-byte ones, checked at run
   time) into a buffer with at least 128 spare places. Keep a scalar decoder as the reference and as the fallback.
   Say in the module comment that this is QMX-style, written from its published idea in blocks of 128, and not checked against the author's code.
   Unit tests: the edge lists of `pfor128_skip`; every one of the 15 cases, full and as a partly used last word; the repeat
   limit of 16 words, with 128 items of 32 bits (32 words, 2 selectors, tested on the gap part alone); 128 zeros (one selector, no word); trailing zero bytes dropped; vector against scalar decoder; superblocks= equal to `pfor128_skip`; timed against
   counting reader.
5. Measurement: total, blocks= and superblocks= bytes and round trip at 32/1, 64/1, 128/1; replay medians and p99 at A and C, with maxima and
   superblock medians apart. Baselines: dense SIMDBP first (37.488 GB, 425.30 / 260.30 us), `pfor128_skip` (3,530,650,162 / 3,248,837,563 /
   3,045,227,294 B; blocks= 2,617,818,483; 786.97 / 330.05 us), and the best that fits, `sb_containers_nibbles_implied` (3,085,265,915 B at 64/1,
   397.27 / 210.54 us). The blocks= difference to `pfor128_skip`, plus 1 byte per block (11,740,764 blocks), is the exact price of the gap codec.
6. Success: round trip on all terms, both readers pass the frozen checks, superblocks= equals 912,831,679 / 631,019,080 / 427,408,811 B, blocks= the
   same at every S. The row is useful whether it fits or not. A second round is earned only if 64/1 is below 3,085,265,915 B, which needs
   blocks= below 2,454,246,835 B. Stop if a round trip fails or superblocks= differs (a bug).
7. Run time: `pfor128_skip` ran with the same frame inside its 10-minute plan. Plan 10, hard limit 30.

