id: 20261226-09
expected_minutes: 10
hard_limit_minutes: 30
geometry: 32/1,64/1,128/1

Format name to register: `alt_dense_sparse_search` (`bs1_bench --format alt_dense_sparse_search --sb 32,64,128`).

1. Question: how fast is the uncompressed alternating dense/sparse layout, the main form Parker described ("near-random
   access"), when its headers can be binary searched?
2. Hypothesis and mechanism: `alt_dense_sparse` (4.385 GB at 64/1) stores plain 2-byte slots and plain values, so nothing has to be
   unpacked. Only its stretch headers get in the way, because they hold counts since the previous stretch and must be added up from
   the region's start. Holding totals so far instead takes the same number of bytes and makes every read a binary search.
3. Prediction (written before the run). Size: exactly equal to `alt_dense_sparse`: 4,670,163,093 / 4,385,079,719 /
   4,162,415,843 B at 32/1, 64/1, 128/1 (64/1 is 0.117 x dense SIMDBP), because every field keeps its width. Any other number is a bug.
   Replay at 64/1: A median 500 us (range 380 to 650) = 1.18 x dense SIMDBP, C 250 us (range 190 to 320) = 0.96 x.
4. What changes, relative to `alt_dense_sparse`, at both levels: only the meaning of three 2-byte fields. This is a new format name with
   the same size on purpose: judge it on replay time, and do not drop it as redundant.
   - Region table entry, still 10 bytes: u16 region number, u32 body offset, u16 P (dense stretches), u16 N (ALL sparse postings
     of the region, instead of the tail only).
   - Stretch header, still 6 bytes: u16 sparse postings before the stretch (total since the region's start), u16 first slot, u16 dense
     bytes before the stretch (total since the region's start), instead of the length. A stretch's length is the next header's dense
     total minus its own; for the last one, the region's dense byte count minus its own. The dense byte count is the body's
     length minus 6 P minus 3 N; the body ends at the next region's offset, or at the end of the row.
   - Unchanged: 65,536-slot regions, `split` at price 3, `arrange`, then all sparse slots (u16), all sparse values (u8), all dense
     bytes. Leave `alt_dense_sparse.rs` alone apart from making helpers visible if needed. Use `try_from`, not casts.
   How the two reads find their bytes:
   - All superblock maxima: from the superblock level alone. Per region, one loop over the sparse slots and values, and one over the
     stretches with `add_dense`. No merge is needed.
   - One superblock: its S documents lie in one region. Find the region (binary search, or the cursor's last region). Binary
     search the stretch headers for the last one starting at or before the superblock's first slot; add the overlap of it and of any
     later stretch that starts inside the superblock. The sparse totals of the headers around the superblock bound a short range
     of the sparse slots; binary search the first slot in that range and add postings until a slot is past the superblock.
     Never walk headers from the region's start.
   Unit tests: empty list; one posting at slot 0 and at the last slot; a full region (65,536 dense bytes, one stretch); no
   stretches at all; a stretch across a region boundary; a superblock covered by one stretch; one that holds the end of a stretch,
   sparse postings and the start of the next; row length equal to `alt_dense_sparse`'s on random lists; every superblock read
   compared with the full decode.
5. Measurement: bytes and round trip on all terms at 32, 64, 128; replay median and p99 at 64/1, A and C. Baselines: dense SIMDBP
   (37.488 GB, 425 / 260 us) first; then `t56_bitmap` (4.529 GB, 357 / 195 us), the nearest layout in size, and
   `sb_containers_nibbles_implied` (3.085 GB, 397 / 211 us).
6. Success: exact predicted bytes, round trip on all terms, and at most 1.10 x dense SIMDBP at A and C. Informative failure: correct but
   slower; then report maxima and superblock reads apart. It cannot become the smallest layout; it answers whether the
   alternating idea gives fast reads at block size 1. Stop: if A is above 1.50 x, the uncompressed variant gets no second round.
7. Run time: about 10 minutes (bench 2 to 4, replay 1 to 3); hard limit 30.

