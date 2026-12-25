id: 20261224-05
expected_minutes: 8
hard_limit_minutes: 24
geometry: 32/1,64/1,128/1

Format name to register: `alt_dense_sparse` (file `src/bs1/formats/alt_dense_sparse.rs`).
Benchmark: `bs1_bench --format alt_dense_sparse --sb 32,64,128`.

1. Question. How small is an index with no bit-packing at all, if each list alternates between dense stretches (one byte
   per document, zeros included) and sparse stretches (uncompressed document and value pairs), with the boundaries
   placed where the data changes? This is item 4 of Vishwath's queue, method family 6, never tested here.
   Important: the preprint (arXiv 2611.28555) is not in the repo. This layout follows the one-line description in
   program.md, not the paper, and the report must say "in the style of", not "the preprint's format".

2. Hypothesis and mechanism. A dense stretch costs 1 byte per document, a sparse posting costs 3 bytes (2 for the
   document, 1 for the value). So dense wins where more than about a third of the documents are present. The document
   order (BP, which puts similar documents together) creates such stretches: from the BS1_1 occupancy counts, about
   561 M of 1,501 M postings (37 %) sit in aligned 32-document spans at least a third full. Placing boundaries freely
   should do a bit better than fixed groups. The other 63 % pay 24 bits each, so it should land far above the
   bit-coded formats, close to `t56_bitmap`, which uses fixed groups of 256 with 2-byte pairs and bit-packing.

3. Prediction, written before the run. Block level: with aligned 32-document spans the arithmetic is 967 MB dense plus
   940 M x 3 B = 2,821 MB sparse = 3,788 MB before headers. Free boundaries gain some, headers cost some: about
   3,700 MB (range 3,450 to 3,900), the same at every S. Superblock level at 64/1: about 700 MB (range 550 to 900; less
   certain, I have no run statistics for that level). Total at 64/1 about 4.4 GB (range 4.0 to 4.8) against
   4.529 GB for `t56_bitmap`. Bound: with everything sparse the block level is 4,503 MB plus region headers, and the
   chosen split can never cost more than that.

4. What changes, what stays fixed. A new layout, used the same way at both levels (documents at the block level,
   superblock numbers at the superblock level); the superblock level is stored, not derived. All integers little-endian.
   - An empty row is 0 bytes. Otherwise: u16 number of nonempty regions, where a region is 65,536 consecutive slots.
   - Region table, 10 bytes per nonempty region: u16 region number, u32 byte offset of its body from the start of the
     row, u16 number of dense stretches P, u16 number T of sparse postings after the last dense stretch.
   - Region body: P stretch headers of 6 bytes (u16 count of sparse postings before this dense stretch, u16 first slot,
     u16 length minus 1); then all sparse slots as u16; then all sparse values as u8; then all dense bytes, stretch
     after stretch, with 0 for an absent slot.
   Choosing the split: per region, the exact minimum with a two-state pass over the postings. S[i] and D[i] are the
   smallest cost of the first i postings with posting i sparse or dense. S[i] = min(S[i-1], D[i-1]) + 3.
   D[i] = min(D[i-1] + gap, D[i-1] + 7, S[i-1] + 7), where gap is slot(i) - slot(i-1) and 7 is a new 6-byte header plus
   the posting's own byte. Start with S = 0 and D = infinity. Keep one choice per state and walk back. Dense stretches
   start and end on a posting. On ties prefer continuing a dense stretch, then sparse, so the output is deterministic.
   No bit-packing and no compressed sparse stretches: those are the optional next step, after this row exists.
   Unit tests: empty; one posting at slot 0 and at the last slot; a full region of 65,536; a stretch crossing a region
   boundary (it must split there); alternating dense and isolated postings; random at densities 1 %, 33 %, 90 %;
   the encoded length equals the cost from the two-state pass plus table bytes; on short lists (up to 12 postings) the
   pass equals a brute-force search over all splits.

5. Measurement and baseline. Exact bytes per level and round trip of all terms. Main comparison: `t56_bitmap`, block and
   superblock level separately (also counted directory, fixed groups). Then dense `simdbp`, then
   `bic_pfor32_sbd_dir` as the smallest measured format with a directory. Say plainly what the directory covers: it
   jumps to a 65,536-slot region, and inside a region a reader still scans the stretch headers. That is weaker than
   `t56_bitmap`'s lookup, so a size win here is not a like-for-like win. Read cost is not measured.

6. Success: round trip on all terms, blocks= identical at every S and inside the range. Informative either way: below
   `t56_bitmap`'s 3,775 MB block level means free boundaries are worth more than 1-byte offsets and bit-packing; above
   it means the opposite. Failure: round-trip failure, or a block level above 4,503 MB plus headers (the split search
   is then wrong). Stop: do not add a finer directory or compression in this task.

7. Run time. No bit coding, but one extra pass over the postings per level; `t56_bitmap` took 96 s. About 3 to 5
   minutes; planned 8.

