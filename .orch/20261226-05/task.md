id: 20261226-05
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format name to register: `pfor128_skip`. Job: `bs1_bench --format pfor128_skip --sb 32,64,128`, then the replay at 64/1.

1. Question: what do size and replay time look like for a compressed inverted index with PATCHED blocks of 128 postings and one skip entry per
   block, a fairer inverted-index reference than the unpatched `bp128_skip`?
2. Hypothesis and mechanism: at block size 1 the block maxima are the postings, so this is the ordinary layout the others should be judged
   against (open questions 10b and 40d). In `bp128_skip` one large gap or value widens its whole block. Patching packs a block at a smaller width
   and stores the few items that do not fit separately, as exceptions.
3. Prediction (ESTIMATED): 64/1 about 3.23 GB (range 3.12 to 3.35), against 3.645 for `bp128_skip`. Arithmetic for blocks= about 2.60 GB (2.49 to
   2.72): gaps about 1.09 GB (OptPFD gaps measured near 1.10 GB with 4-byte headers), values about 1.37 GB (7.3 bits; 32-value patched chunks
   cost about 7.11), skip entries 0.117 GB, and about 0.03 GB because exceptions are stored more simply than in OptPFD. superblocks= 0.631 GB.
   32/1 about 3.51 GB, 128/1 about 3.03 GB.
   Replay: A median about 680 us = 1.60 x dense SIMDBP (range 560 to 850), C about 295 us = 1.13 x (240 to 370). Expected to miss at A,
   because a read still decodes at least one block of 128 to get about 4 postings; it is run for breadth and as a reference.
4. What changes, against `bp128_skip`: how a block is packed, and a faster reader for short last blocks. Everything else stays.
   Superblock level: byte for byte that of `bp128_skip` (chunk entries with the first posting block, superblock numbers, maxima, no counts).
   Document level (`blocks`), per term, empty term = 0 bytes:
   - u32 number of postings, then one 10-byte skip entry per block: u32 last document, u32 offset of the block's payload, u8 for the gaps, u8 for
     the values. In each of these two bytes the low 5 bits are the packing width b and the top bit says "this part has exceptions";
   - one payload per block: the gap part, then the value part. The items are the gaps minus 1 (first gap as in `bp128_skip`, so document 0 must
     work) and the values. A part is the low b bits of all its items (full blocks: plain `BitPacker4x::compress`; the short last block: plain bit
     stream, least significant bit first, filled up to a whole byte). If the top bit is set it is followed by u8 e = number of exceptions, u8 h =
     bits of the largest (item >> b), e index bytes in rising order, and the e values (item >> b) at h bits each, filled up to a whole byte.
   - The encoder tries every b from 0 to the width of the largest item and keeps the one with the fewest bytes for that part; on a tie it takes the
     larger b (fewer exceptions).
   The two reads:
   - All superblock maxima: the superblock level only, exactly as the `bp128_skip` reader does it (the public `Timed::maxima` of
     `readers/sb_containers_simd.rs`; `sb_containers::Reader.read_maxima` for the counting reader).
   - One superblock: binary search for the chunk entry and test the superblock's bit, so an empty one stops there. Search the skip entries from the
     entry's posting block for the first block whose last document is at or after the superblock's first one. Decode that block: unpack b bits, add
     item >> b << b at the exception places, THEN sum up the gaps, then the values the same way. Go on to the next block only while the superblock may
     continue. Keep the last decoded block in the State. A payload ends where the next entry's payload starts, or at the end of the level.
   In the timed reader decode the short last block with unaligned 8-byte loads and masks instead of bit by bit. That changes the reader as well
   as the bytes, so the report must not credit a time difference against `bp128_skip` to patching alone.
   Unit tests: lists of 1, 127, 128, 129 and 256 postings; document 0; the last document of the collection; 128 consecutive documents (b = 0, no
   exceptions); one gap over 1 million among gaps of 1; one value 255 among values of 1; blocks with exceptions in the first and the last place;
   exceptions in a short block; a superblock spread over two blocks; no part larger than plain packing at the full width; timed against counting reader.
5. Measurement: total, blocks= and superblocks= bytes and round trip at 32/1, 64/1, 128/1; replay medians and p99 at A and C, with maxima and
   superblock medians apart. Baselines: dense SIMDBP first, `bp128_skip` (3,926,821,600 / 3,645,009,001 / 3,441,398,732 B; blocks= 3,013,989,921;
   708.21 / 304.96 us), `pef` at 64/1 (3.152 GB, 915 / 559 us, no directory), and `sb_containers_nibbles` (3.201 GB, 396 / 210 us).
6. Success: round trip on all terms, both readers pass the frozen checks, superblocks= equals 912,831,679 / 631,019,080 / 427,408,811 B, blocks= the
   same at every S and below 3,013,989,921. The row is useful whether it fits or not. A second round is earned only below 3.20 GB at 64/1, or
   at most 1.10 x at both configs. Stop if a round trip fails or blocks= is not smaller than that of `bp128_skip` (a bug, since the encoder
   can always choose the full width).
7. Run time: `bp128_skip` took 3 min; trying all widths adds encode time. Plan 10, hard limit 30.

