OBJECTIONS 20261216-06
1. claim: the directory gives "bounded" reads, so bic_pfor32_sbd_dir is a usable layout "with aid".
   objection: Bounded does not mean cheap. In block-max pruning, reading a superblock maximum is the hottest access. Here `superblock_max_at` (bic_pfor32_sbd_dir.rs, test-only) needs a binary search over a directory stored at the end of the stream, then a jump to pos_off, then a full recursive BIC decode of up to 128 positions, then a branchy scan for the rank, then up to 7 width nibbles, and only then the payload. That is several dependent memory reads for each superblock bound. Dense SIMDBP reads a superblock maximum by direct index. `value_at` also pays one 128-posting BIC decode, a prefix sum over headers and a patch loop. decode_proxy_ns is NA, so nothing shows this aid makes the format competitive to read. It only shows the read touches a bounded amount of data.
   would settle it: a read-cost proxy (ns per superblock_max_at and per value_at on sampled query terms) against dense simdbp and t56_bitmap at the same geometry. Until then, label the total "size with a bounded-touch aid", not "usable".
   severity: high

2. claim: Question 1, "is the format still the smallest once the directory is counted?"
   objection: The only other measured row with an access aid is t56_bitmap. Every other comparison sets "with aid" against "no aid". By the bare numbers the answer is not even yes. At 32/1, bic_pfor32_sbd_dir (2,916,895,091 B) is larger than pef_vpack32_sbd_res (2,894,962,067 B) and larger than bic_vpack32_sbd (2,768,786,378 B), and both of those carry no aid (results.tsv rows 20261216-01 and -03). At 64/1 its lead over pef_vpack32_sbd_res is 6.06 MB, and that competitor still has its own aid uncounted. The "-344 MB vs pef" figure in the prediction depends on whether pef's partition headers give comparable bounded reads, including superblock rank, and nobody has shown that.
   would settle it: give each competitor (pef_vpack32_sbd_res, bic_vpack32_sbd, pef) its own counted aid with the same read bounds, or say explicitly that only t56_bitmap is a like-for-like comparison.
   severity: high

3. claim: the full-data round trip proves the bounded-read path is correct on the real data.
   objection: On the full data, decode_blocks only checks that each directory field equals a value computed by walking the stream in order. It checks `b.pos(i) != pos` before decoding, so it never decodes from pos_off independently. decode_superblocks still finds ranks by decoding every position (`positions(b.bare)`) and never uses sb_rank. The actual random-access logic is exercised only on small synthetic lists in unit tests (n up to 19,001 docs, 600*sb docs). That logic covers the locate partition_point, the straddling-rank loop, the `c % 8 == 7` backward computation from the next sample or the byte-padded end, and the header prefix sum. The bench never calls value_at or superblock_max_at.
   would settle it: run value_at and superblock_max_at against the full decode for a sample of real terms (including the longest terms and terms with m > 256 occupied superblocks) in bs1_bench or an offline check.
   severity: medium

4. claim: the aid costs +188 MB at the block level, so "with aid the best gives back nearly everything" (HANDOFF prediction §3).
   objection: This is the cost of one deliberately naive directory, not the cost of an aid. Each entry stores 4 raw u32 fields. last_doc duplicates information the frame header already holds: each frame already starts with a varint last-doc delta and a varint length (`frame()`). pos_off and val_off are absolute u32 values where small relative deltas would do. The task forbade compressing or sampling the directory, so 187,852,224 B is an upper bound. Reading it as "the price of access" overstates the cost and understates the format.
   would settle it: a follow-up with a sampled directory (one entry per 2/4/8 blocks), or with delta-coded fields and the redundant frame varints dropped, measured by the frozen bench.
   severity: medium

5. claim: the coder's report states the result.
   objection: The report leaves out what §5 required: E, the superblock deltas, and the comparisons with the baselines. It also says "All size savings came from superblock data", which is wrong or meaningless; the format adds bytes in both streams. From the rows: E = (2,466,938,763 - 2,279,086,539) / 16 = 11,740,764 exactly, the same at every S and inside the predicted range. The superblock deltas are +7,282,372 / +5,494,292 / +4,037,100 B, inside the predicted ranges. The prediction held, but the planner must record these numbers itself and not quote the report.
   severity: low

6. claim: this geometry's numbers generalize ("16 bytes per 128 postings, independent of S").
   objection: Measured on one dataset (BP-ordered SPLADE v3), at block size 1 only. Rows say `excl_term_dictionary`, but the reader finds the directory at `blocks.len() - 16E`, so it needs each term's stream length. Those per-term lengths and offsets are excluded from every row. All rows exclude them equally, but the claim "no extra header" holds only because that metadata lives in the uncounted dictionary.
   would settle it: state the term-dictionary fields this format needs and their size, or keep the claim limited to this geometry and dataset.
   severity: low

7. claim: the corruption tests show the decoders reject a bad directory.
   objection: Each test flips bit 0 of one entry only (entry 1, `second`) and bit 0 of the last three u32 values in the superblock stream. Nothing tests the stored m with a change that still passes the count check, nothing tests sb_rank in the last entry, and nothing tests val_off for a term whose value stream crosses a large bit offset. val_off is a u32 bit offset, so it would wrap if a term's value stream ever exceeded 2^32 bits (about 537 MB). That is unlikely here, but nothing asserts it.
   would settle it: an assertion in the encoder that the offsets fit in u32, plus corruption tests on the last entry.
   severity: low
