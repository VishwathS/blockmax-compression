id: 20261226-03
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format name to register: `bp128_skip`. Job: `bs1_bench --format bp128_skip --sb 32,64,128`, then the replay at 64/1.

1. Question: what do the size and the replay time look like for an ordinary compressed inverted index, made of blocks of 128 postings
   with bit-packed document gaps and values and one skip entry per block?
2. Hypothesis and mechanism: at block size 1 the block maxima are the postings, so this is the plain reference the other layouts should be
   judged against (open question 10b), and the fast posting codecs have no timed row. Packing 128 gaps at the width of the largest one is
   very fast to decode, but one jump widens 127 other gaps, and one read decodes a whole block of 128 to get about 4 postings.
3. Prediction (ESTIMATED): 64/1 about 3.79 GB (range 3.55 to 4.05). Arithmetic: gaps about 8.5 bits per posting (patched packing took
   about 5.9, interpolative 5.04) = 1.59 GB; values about 7.7 bits = 1.44 GB; skip entries 10 bytes x 11.74 M blocks = 0.12 GB; superblock
   level 978.9 MB minus the counts (347.9 MB) = 0.63 GB. 32/1 about 4.07 GB, 128/1 about 3.58 GB.
   Replay at 64/1: A median about 600 us = 1.41 x dense SIMDBP (range 480 to 760), C about 300 us = 1.15 x (250 to 380). Expected to miss
   the target and to be larger than the containers; it is run as a reference, for breadth.
4. What changes: a new layout; nothing is shared with the containers except the superblock numbers and maxima.
   Document level (`blocks`), per term, empty term = 0 bytes:
   - u32 number of postings; the number of blocks follows from it (128 postings each, the last one may be shorter);
   - one 10-byte skip entry per block: u32 last document, u32 offset of the block's payload, u8 gap width, u8 value width;
   - the payloads: gaps minus 1 (consecutive documents cost 0 bits) at the gap width, then the values at the value width, each width
     being that of the block's largest item. The block before gives the starting document; the first block of a term starts from
     "none", so document 0 must work. Full blocks: the `bitpacking` crate already used by `src/bp128.rs` (`BitPacker4x`,
     `compress_strictly_sorted` and its inverse for documents, plain `compress` for values). The short last block: the same widths, plain
     bit stream, least significant bit first, each part filled up to a whole byte.
   Superblock level: the format of `sb_containers` without the count bytes: u16 number of chunks; 11-byte entries (u16 chunk number,
   u8 occupied superblocks - 1, u32 offset of the chunk's body, u32 number of the first posting block that reaches into this chunk);
   then per chunk the superblock numbers (list, or 32-byte bitmap from 32 on) and the maxima.
   The two reads:
   - All superblock maxima: the superblock level only. The entry size and body start are those of `sb_containers`, and the maxima pass does
     not use counts, so the timed reader should be able to call the public `Timed::maxima` of `readers/sb_containers_simd.rs` unchanged;
     check that (its 8-byte loads need the padding after the last maximum, and its scalar fallback must not touch counts either). If it
     does not hold, write your own pass. Do not edit that file.
   - One superblock: binary search for the chunk entry and test the superblock's bit, so an empty one stops there. Then search the skip
     entries, starting at the entry's posting block, for the first block whose last document is at or after the superblock's first one;
     decode that block (and the next ones while the superblock continues) and keep the documents inside the superblock. Keep the last decoded
     block in the State, so that a second read in the same block decodes nothing. No earlier block is decoded.
   Unit tests: lists of 1, 127, 128, 129 and 256 postings; document 0; the last document of the collection; a run of 128 consecutive
   documents (gap width 0); a superblock spread over two and, at 128/1, over a block boundary in its middle; a gap over 1 million;
   maximum 255; the timed reader against the counting one.
5. Measurement: total, blocks= and superblocks= bytes and round trip at 32/1, 64/1, 128/1; replay medians and p99 at 64/1, A and C.
   Baselines: dense SIMDBP (37.488 GB, 425.3 / 260.3 us), `sb_containers_simd` (3.456 GB, 326 / 181 us) and `pef` (3.152 GB, 915 / 559 us,
   scalar reader, no directory). blocks= must be the same at all three S, because the document level does not depend on S.
6. Success: round trip on all terms, both readers pass the frozen checks, blocks= equal at every S. The result is useful whether it
   fits or not. The family earns a second round only if it is under 3.456 GB, or at most 1.10 x at both configs under 3.8 GB. Stop if a
   round trip fails.
7. Run time: about 10 min; hard limit 30 min.

