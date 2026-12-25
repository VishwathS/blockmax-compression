id: 20261225-03
expected_minutes: 6
hard_limit_minutes: 18
geometry: 32/1,64/1,128/1

Format name to register: `t56_fdir` (file `src/bs1/formats/t56_fdir.rs`).
Benchmark: `bs1_bench --format t56_fdir --sb 32,64,128`.

1. Question. What does the current best 128/8 layout (sparse/dense groups with a fused directory) cost at block size 1
   when it is really encoded and measured? So far that number (6.939 GB at 64/1) is a size model, yet it is our
   comparison closest to Parker's own hybrid.

2. Hypothesis and mechanism. Each level of a term is cut into groups of 256 slots. A group is stored as (position,
   value) byte pairs if it has at most 56 nonzeros and the pairs are smaller, otherwise bit-packed. The fused directory
   keeps everything needed to find 32 groups in one 100-byte record, so a read needs only the record and the group. It
   has entries for empty groups too. At block size 1 only 18 % of document groups are occupied, so most directory bytes
   describe nothing: about 3.09 GB of directory against 3.08 GB of data at the document level.

3. Prediction, written before the run, exact to the byte (BS1_1 and BS1_2 models): each row costs 48 bytes + 100 bytes
   per started 32 groups + the group payload.
   blocks= 6,172,531,606 at every S. superblocks= 1,068,466,260 / 766,039,074 / 534,996,462 at 32 / 64 / 128.
   Total 7,240,997,866 / 6,938,570,680 / 6,707,528,068 B.

4. What changes, what stays fixed. Baseline: `t56_bitmap` (20261216-02). Only the directory changes; the group payload
   bytes and the sparse/dense rule are the same. Row layout: 16-byte header (row length in slots as u32, payload bytes
   as u32, 8 zero bytes); one 100-byte record per started 32 groups: u32 start of the record's first payload in
   2-byte words, 32 kind bytes (0 = empty, 1-8 = packed at that width, 8 + count = pairs), 32 u16 word offsets from that
   start; the payload; 32 zero bytes. The last record is padded with empty entries. A term with no postings still
   stores its full directory, as in the model. Both levels use the same layout. The decoder must find each group through
   its record, not by walking the payload. Preferred implementation: share the group encode and decode code with
   `t56_bitmap.rs`, whose output must not change and whose tests must not be weakened.
   Unit tests: empty term; 1, 32 and 33 groups; a partial last group; counts of 56 and 57; the tie between pairs and
   packing (15 and 16 ones); a full record of 8-bit packed groups (largest relative offset); random lists; row length
   equals the formula in item 3; payload bytes equal those of `t56_bitmap`.

5. Measurement and baseline. Exact bytes and round trip of all terms. Lead with dense `simdbp` (39.190 / 37.488 /
   36.440 GB), then `t56_bitmap` (4.810 / 4.529 / 4.305 GB; the difference is directory bytes only), then `pef`.

6. Success: round trip on all terms and equality with the model at both levels and every S. Any difference is a finding:
   report which level and how many bytes per row, and do not adjust the format to match. This is a reference row and
   cannot become the best. Our layout follows the lab's description of the fused directory; it is not checked byte for
   byte against Parker's code, so the report must not call it Parker's format. Stop: no other threshold.

7. Run time. `t56_bitmap` took 96 s in the benchmark; this writes about 2.4 GB more, so planned 6.

