id: 20261224-08
expected_minutes: 6
hard_limit_minutes: 18
geometry: 32/1,64/1,128/1

Format name to register: `sb_containers` (file `src/bs1/formats/sb_containers.rs`).
Benchmark: `bs1_bench --format sb_containers --sb 32,64,128`.

1. Question. What does an index cost if every occupied superblock stores its documents either as a short array of
   positions or as a bitmap, whichever is smaller, and every superblock maximum can be read without touching the document
   level? This is item 5 of Vishwath's queue (array-or-bitmap containers, as in Roaring bitmaps: Chambi, Lemire, Kaser
   and Godin 2016), a method family with no measured row here yet.

2. Hypothesis and mechanism. Inside a superblock of S documents a position fits in one byte, and a bitmap costs S/8 bytes
   whatever it holds. So an array wins below S/8 documents and a bitmap wins from there on. At 64/1 half the occupied
   superblocks hold one document (one byte), while the clustered ones that the document order creates hit the 8-byte
   limit. Unlike the smallest formats here, superblock numbers are stored, not derived, so a search can read all
   superblock maxima of a term directly. The question is what that convenience costs.

3. Prediction, written before the run. The block level is exact arithmetic from the measured occupancy histogram: sum
   over occupied superblocks of min(documents, S/8), plus one byte per value (1,500,950,638):
   - 32/1: 924,934,550 + values = blocks= 2,425,885,188
   - 64/1: 975,751,660 + values = blocks= 2,476,702,298
   - 128/1: 1,016,714,959 + values = blocks= 2,517,665,597
   Superblock level: 2 bytes (maximum, count) for each of 462,324,076 / 347,872,002 / 254,622,657 occupied superblocks,
   which is exact, plus superblock numbers and chunk entries, which are estimated: about 1,415 / 1,016 / 715 MB
   (ranges 1,200 to 1,727 / 880 to 1,214 / 620 to 850; the upper ends are hard bounds, up to rounding).
   Total about 3.84 / 3.49 / 3.23 GB, against 4.529 GB at 64/1 for `t56_bitmap`.

4. What changes, what stays fixed. A new layout with raw one-byte values; no bit-packing, residuals or patching. All
   integers little-endian. A chunk is 256 consecutive superblocks; only chunks with a posting are stored.
   An empty term is 0 bytes at both levels. Otherwise `superblocks` is:
   - u16: number of stored chunks;
   - one 11-byte entry per stored chunk: u16 chunk number; u8 n - 1, where n is its number of occupied superblocks;
     u32 byte offset of the chunk's body in `superblocks`; u32 byte offset of the chunk's body in `blocks`;
   - one body per chunk: the occupied superblocks' numbers inside the chunk, as an array of n bytes if n < 32, otherwise
     as a 32-byte bitmap (least significant bit first); then n bytes of maxima; then n bytes of (documents - 1).
   `blocks` holds one body per chunk: first one container per occupied superblock, in order, then the raw values of all
   the chunk's postings in document order. A container for k documents is k bytes of offsets inside the superblock if
   k < S/8, otherwise a bitmap of S/8 bytes. The kind follows from k, so no flag is stored.
   To fetch one superblock: find its chunk entry, find its number in the chunk, then add up the container sizes and
   document counts of the superblocks before it (at most 255 count bytes). No posting before it is decoded.
   `decode_superblocks` must use only `enc.superblocks`.
   Unit tests: empty; one posting at document 0 and at the last document; superblocks with S/8 - 1, S/8, S/8 + 1 and S
   documents; chunks with 31, 32 and 256 occupied superblocks; a gap of whole empty chunks; a short last superblock;
   random at 1 %, 33 %, 90 %; encoded lengths equal the formula above; `decode_superblocks` still works when `enc.blocks`
   is emptied; one small term checked against hand-written bytes. Also a `read_superblock` helper that returns one
   superblock's maximum and postings through the entries, checked against the full decode for every superblock of the
   synthetic lists.

5. Measurement and baseline. Exact bytes per level and round trip of all terms. Lead with `t56_bitmap` (also finds a group
   without decoding earlier postings and also stores its superblock level separately; its groups are 256 documents), then
   `bic_pfor32_sbd_res_dir` (smallest format that can fetch one superblock, but it decodes all positions to read all
   maxima), then dense `simdbp`. State both abilities separately: fetch one superblock, and read all maxima of a term.
   Bytes only; read cost is not measured.

6. Success: round trip on all terms and blocks= equal to the three predicted numbers to the byte. As a method it is worth
   keeping in view if the 64/1 total is below `t56_bitmap` by 10 % (at most 4.076 GB). Failure: a round-trip failure, or
   blocks= off by any amount (then the layout or my arithmetic differs; find out which before reporting). Stop: do not
   compress values, maxima or counts in this task; the raw row has to exist first.

7. Run time. No bit coding; `t56_bitmap` took 96 s for the same three geometries. Planned 6 for the whole job.

