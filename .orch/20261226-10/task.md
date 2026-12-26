id: 20261226-10
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format name to register: `s16_pfor128_skip`. Job: `bs1_bench --format s16_pfor128_skip --sb 32,64,128`, then the replay at 64/1.

1. Question: what do size and replay time become if the document gaps of our inverted index with skip entries are stored in Simple16 instead of
   patched bit-packing?
2. Hypothesis and mechanism: Simple16 packs as many numbers as fit into each 32-bit word (28 data bits, 16 fixed ways to split them). It adapts
   every 1 to 28 gaps, where a patched block has one width for 128 gaps, so it should follow the short dense runs that the document order
   creates. Against that, each word pays 4 bits for its layout and often leaves bits unused. Parker named Simple16; at block size 1 it has no row.
   Only the gaps use it. Its layouts fit our values badly: 7-bit values go 4 to a word (8 bits each) and 8-bit values 3 to a word
   (10.7 bits), so by arithmetic it would mostly lose to plain bytes there. This also makes the gap codec the only change.
3. Prediction (ESTIMATED): 64/1 about 3.33 GB (range 3.23 to 3.47), against 3.249 for `pfor128_skip`. blocks= about 2.70 GB (2.60 to 2.84): gaps
   1.22 GB (1.12 to 1.36; the patched gaps are about 1.13), values about 1.37 GB, skip entries 0.106 GB. superblocks= 0.631 GB.
   32/1 about 3.61 GB, 128/1 about 3.13 GB.
   Replay: A median about 1,050 us = 2.47 x dense SIMDBP (range 850 to 1,400), C about 460 us = 1.77 x (380 to 580). Expected to miss: a read
   still decodes a whole block, and Simple16 decodes word by word with a branch or a table lookup each. It is run for breadth.
4. What changes, against `pfor128_skip`: only the gap part of each payload, and the skip entry loses the byte that held the gap width.
   Superblock level: byte for byte that of `pfor128_skip` (use `encode_superblocks` of `bp128_skip.rs`).
   Document level (`blocks`), per term, empty term = 0 bytes:
   - u32 number of postings, then one 9-byte skip entry per block of 128: u32 last document, u32 offset of the block's payload, u8 for the values
     (width and exception bit, as in `pfor128_skip`);
   - one payload per block: the gaps minus 1 (counted as in `pfor128_skip`) with `s16_encode` of `src/lab/simple.rs`, each block its own stream, then
     the value part exactly as `push_part` of `pfor128_skip.rs` writes it. The value part starts where the gap words end.
   Raising the visibility of helpers in `pfor128_skip.rs`, `bp128_skip.rs` and their readers is fine; do not change what they do.
   The two reads:
   - All superblock maxima: the superblock level only, as the `pfor128_skip` readers do it (`Timed::maxima` of `readers/sb_containers_simd.rs`;
     `sb_containers::Reader.read_maxima` for the counting reader).
   - One superblock: as in the `pfor128_skip` readers. Binary search for the chunk entry, test the superblock's bit, search the skip entries from
     the entry's posting block, decode that block (Simple16 gaps, running sum, patched values), keep it in the State, and go on to the next block
     only while the superblock may continue.
   In the timed reader do not use the plain `s16_decode` loop. Suggested: one `match` on the 4-bit layout with fixed shifts and masks per arm,
   always writing all slots of the word into a buffer with 28 spare places. Test it against `s16_decode`.
   Unit tests: the edge lists of `pfor128_skip`; words of every one of the 16 layouts; a last word that is only partly used; a
   superblock spread over two blocks; hand-written bytes for one short list; superblocks= equal to `pfor128_skip`; timed against counting reader.
5. Measurement: total, blocks= and superblocks= bytes and round trip at 32/1, 64/1, 128/1; replay medians and p99 at A and C, with maxima and
   superblock medians apart. Baselines: dense SIMDBP first (37.488 GB, 425.30 / 260.30 us), `pfor128_skip` (3,530,650,162 / 3,248,837,563 /
   3,045,227,294 B; blocks= 2,617,818,483; 786.97 / 330.05 us), and the best that fits, `sb_containers_nibbles_implied` (3,085,265,915 B at 64/1,
   397.27 / 210.54 us). The blocks= difference to `pfor128_skip`, plus 1 byte per block (11,740,764 blocks), is the exact price of the gap codec.
6. Success: round trip on all terms, both readers pass the frozen checks, superblocks= equals 912,831,679 / 631,019,080 / 427,408,811 B, blocks= the
   same at every S. The row is useful whether it fits or not. A second round (faster reader) is earned only if 64/1 is below 3,085,265,915 B, which
   needs blocks= below 2,454,246,835 B. Stop if a round trip fails or superblocks= differs (a bug).
7. Run time: `pfor128_skip` ran with the same frame inside its 10-minute plan. Plan 10, hard limit 30.

