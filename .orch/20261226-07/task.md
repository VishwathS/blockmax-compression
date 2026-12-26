id: 20261226-07
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format name to register: `alt_packed_sparse_skip` (`bs1_bench --format alt_packed_sparse_skip --sb 32,64,128`).

1. Question: how large and how fast is the alternating dense/sparse layout with bit-packed sparse postings once one
   superblock can be reached without decoding a region of 65,536 documents from its start?
2. Hypothesis and mechanism: `alt_dense_packed_sparse` (3.299 GB at 64/1) has no readers, and its bytes force a slow read:
   stretch headers and gaps are running sums from the region's start. Storing positions in the headers as totals so far
   costs nothing, and one small entry per 32 sparse postings lets a reader binary search and decode one chunk. This is
   Parker's pointer (arXiv 2611.28555, compressed sparse option), in its style only: nobody here has read the paper.
3. Prediction (written before the run). Size at 64/1: 3.45 GB (range 3.36 to 3.58), that is 0.092 x dense SIMDBP and about
   150 MB more than `alt_dense_packed_sparse`. 32/1 about 3.66 GB, 128/1 about 3.28 GB; blocks= equal at every S.
   Arithmetic: roughly 30 million sparse chunks at the document level (ESTIMATED from a 63 % sparse share) x 4 extra bytes
   = 120 MB, plus about 30 MB for the superblock level. Replay at 64/1: A median 650 us (range 500 to 850) = 1.53 x dense
   SIMDBP, C 290 us (range 220 to 380) = 1.12 x. So a miss at A is expected; the point is how far it misses.
4. What changes, relative to `alt_dense_packed_sparse`, at both levels. Same 65,536-slot regions, same `split` with price 2,
   same `arrange`, same plain dense bytes. All integers little-endian.
   - Region table: u16 region count, then per region 10 bytes: u16 region number, u32 body offset from row start, u16 P (dense
     stretches), u16 N (ALL sparse postings of the region, not only the tail). A region's body ends at the next region's
     offset, or at the end of the row.
   - Body, in this order: (a) P stretch headers of 6 bytes: u16 sparse postings before the stretch (total since the region's start),
     u16 first slot, u16 dense bytes before the stretch (total since the region's start). A stretch's length is the next
     header's dense total minus its own; for the last stretch, the region's dense byte count minus its own. (b) one 5-byte
     entry per chunk of 32 sparse postings: u16 first slot of the chunk, one byte with the gap width and value width as
     today, u16 start of the chunk's bits, in units of 2 bytes from the start of (c). (c) the chunks, each padded to 2 bytes:
     first its gaps after the first posting (at most 31, slot minus previous sparse slot minus 1), then its values.
     (d) all dense bytes, up to the body's end.
   - The end of (c) follows from the last chunk's entry and length, so the start of (d) needs no field. The chunk start
     fits u16: at most about 1,025 chunks x 94 bytes = 96 KB. Assert every narrowing (`try_from`), do not cast.
   - Fixed: the frozen files, the existing formats and their bytes. Reuse `split` and `arrange` from `alt_dense_sparse.rs`.
   How the two reads find their bytes:
   - All superblock maxima: from the superblock level alone. Walk its region table; for each region decode the sparse chunks
     in order straight into the bounds and add the dense stretches as plain bytes (`add_dense`). No sort or merge is needed.
   - One superblock: its S documents lie in one region (S divides 65,536). Find the region in the table (binary search, or keep the
     term's last region in the cursor). Binary search the stretch headers for the last one starting at or before the
     superblock's first slot; add the overlap of that stretch and of any later ones that start inside the superblock. Then
     binary search the chunk entries' first slots for the chunk that can hold the first slot, and decode chunks until a chunk
     starts after the superblock. Keeping the last decoded chunk in the cursor is allowed. Never walk from the region's start.
   - Timed reader: unpack a chunk with AVX2 or with unaligned 64-bit loads, not bit by bit, and keep a safe path for reads near the
     end of the slice. The counting reader follows the same steps through the `Probe`.
   Unit tests: empty list; one posting at slot 0 and at the last slot; a full region (65,536 documents); a stretch across a region
   boundary; 1, 31, 32, 33 and 64 sparse postings; a superblock that holds the end of one stretch, sparse postings and the start of
   the next; two chunks inside one superblock; every superblock read compared with the full decode on random lists.
5. Measurement: bytes and round trip on all terms at 32, 64, 128; replay median and p99 at 64/1, A and C (added by the
   orchestrator). Baselines: dense SIMDBP (37.488 GB, 425 / 260 us) first; then `sb_containers_nibbles_implied` (3.085 GB,
   397 / 211 us, the smallest timed layout that fits), `alt_dense_packed_sparse` (3.299 GB, no time) and `pfor128_skip`
   (3.249 GB, 787 / 330 us).
6. Success: round trip on all terms, 64/1 size in range, and at most 1.10 x dense SIMDBP at A and C. Informative failure: correct but
   slower; then report the split between maxima and superblock reads. Failure: size above 3.58 GB, which would mean many
   more chunks than estimated. Stop: no second round of the packed variant if A is above 1.50 x.
7. Run time: about 10 minutes (bench 2 to 4, replay 1 to 3); hard limit 30.

