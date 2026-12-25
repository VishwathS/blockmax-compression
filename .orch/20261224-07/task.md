id: 20261224-07
expected_minutes: 6
hard_limit_minutes: 18
geometry: 32/1,64/1,128/1

Format name to register: `alt_dense_packed_sparse` (file `src/bs1/formats/alt_dense_packed_sparse.rs`).
Benchmark: `bs1_bench --format alt_dense_packed_sparse --sb 32,64,128`.

1. Question. In the alternating dense and sparse layout, how much space is saved by compressing the sparse postings and
   leaving the dense stretches as plain bytes? This is the optional part of item 4 of Vishwath's queue. As before, the
   preprint (arXiv 2611.28555) is not in the repo, so the report must say "in the style of".

2. Hypothesis and mechanism. In `alt_dense_sparse` each sparse posting costs 24 bits (2-byte slot, 1-byte value).
   Neighbouring sparse postings are close together, so the gap between them fits in far fewer than 16 bits. Packing
   gaps and values in chunks of 32, each at the width of its largest entry, should bring a sparse posting to about 17
   bits. Because sparse postings get cheaper, dense stretches are then worth it only where more than about half
   the documents are present, instead of a third, so the split has to be chosen again with the new price.

3. Prediction, written before the run. From the measured occupancy histogram, 395.3 M postings sit in 17.19 M aligned
   32-document spans that are at least half full: 550 MB as dense bytes. The other 1,105.7 M postings cost about 17.1
   bits (gap about 9.5, value about 7.4, chunk header 0.25; the gap width is a guess) = about 2,366 MB. Sum 2,916 MB;
   free boundaries saved about 3 % last time, so blocks= about 2,850 MB (range 2,600 to 3,150), the same at every S,
   against 3,664,442,388 for `alt_dense_sparse`.
   superblocks= about 780 / 560 / 390 MB at 32 / 64 / 128 (64/1 range 480 to 640) against 1,005.7 / 720.6 / 498.0 MB.
   Total at 64/1 about 3.41 GB (range 3.1 to 3.8).

4. What changes, what stays fixed. Baseline: `alt_dense_sparse` (20261224-05). Same regions of 65,536 slots, same u16
   region count, same 10-byte table entries, same 6-byte stretch headers, same plain dense bytes, same layout at both
   levels. Two changes that belong together:
   - Sparse storage. In each region body, the sparse slots and values are replaced by one stream. Take all sparse
     postings of the region in slot order, in chunks of 32 (the last may be shorter). First one header byte per chunk:
     low 5 bits = gap width g (0 to 16), high 3 bits = value width minus 1 (value width 1 to 8). Then, chunk after chunk
     in one bit stream (least significant bit first): the chunk's gaps at g bits each, then its values at the value
     width. Gap = slot - previous sparse slot - 1; for the region's first sparse posting it is the slot itself. Gaps run
     across dense stretches. Pad to a whole byte only at the end of the region's stream.
     Body order: stretch headers, chunk header bytes, bit stream, dense bytes. The number of sparse postings is T plus
     the stretch headers' "before" counts, and the stream length follows from the chunk headers, so nothing else is
     stored.
   - Split price. The same two-state pass, with a fixed price of 2 bytes per sparse posting instead of 3. The pass is
     now a rule of thumb, not an exact minimum, because the true price depends on the chunk; say so in the report. Do not
     tune the price.
   Leave `alt_dense_sparse.rs` output unchanged; sharing its split function with the price as a parameter is fine.
   Unit tests: empty; one posting at slot 0 and at slot 65,535; a full region; a stretch crossing a region boundary; 1,
   31, 32, 33 and 64 sparse postings; g = 0 (runs of consecutive sparse postings, such as 3 in a row) and g = 16; dense
   stretches between sparse postings of one chunk; random at 1 %, 33 %, 50 %, 90 %; one small region checked against
   hand-written bytes.

5. Measurement and baseline. Exact bytes per level and round trip of all terms. Lead with the difference from
   `alt_dense_sparse`, block and superblock level separately; then `pef` (3,152 MB at 64/1; it has no directory); then
   dense `simdbp`; then `bic_pfor32_sbd_res` as the bare best. If a unit test or debug counter can cheaply give the
   number of sparse postings on synthetic data, do not present it as a full-data figure.
   Directory: the table reaches only a 65,536-slot region. Inside it a reader walks stretch headers and now also decodes
   gaps from the region's start, so a read is more expensive than in the baseline. Read cost is not measured.

6. Success: round trip on all terms, blocks= identical at every S and in the range. The compression is worth it for size if
   blocks= falls by at least 10 % (366 MB). Below pef's block level (2,640 MB) would make this family competitive with
   the plain position coders. Failure: a round-trip failure, or blocks= above 3,664 MB (the packing or the split is then
   wrong). The run changes packing and split price together, so do not split the saving between them. Stop: no patched
   chunks, no finer directory, no second price.

7. Run time. `alt_dense_sparse` took 122 s, 3 minutes for the whole job; planned 6.

