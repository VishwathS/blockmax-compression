OBJECTIONS 20261224-03
1. claim: The directory lets a reader fetch one superblock (maximum and block values) without decoding the whole term.
   objection: This covers opening one superblock, not the step search does first, which is reading superblock maxima for the query term to decide what to open. Maxima are packed by occupied-superblock rank, and occupancy is stored only in the block positions. In read_superblock (bic_pfor32_sbd_res_dir.rs) the rank for j comes from BIC-decoding a 128-posting position frame. Getting all maxima of a term therefore means decoding essentially all of its positions. The directory does not bound that, and a superblock-only pass must touch the block stream.
   would settle it: A count of bytes, frames and dependent loads for "all superblock bounds of a query term" against t56_bitmap and dense SIMDBP, or a layout that reads maxima without block positions. Until then, say "single-superblock point access only".
   severity: high
2. claim: This is the smallest format with a counted directory, 1.6-2.0 GB below t56_bitmap.
   objection: The two directories do not buy the same read. t56_bitmap finds a group with a bitmap, rank and offset and decodes no positions. Here a read needs a binary search over 16-byte entries, one or two recursive BIC decodes of 128 elements, a chunk-header walk, a patch loop and a subtraction from the maximum. "Both have a directory" is not like-for-like, and the gap is not a price anyone has shown can be paid.
   would settle it: A read-cost proxy for both on the same query terms. Until then, call it "bounded-touch, cost unmeasured" and do not rank it against t56_bitmap as if equivalent.
   severity: high
3. claim: read_superblock works (success criterion "tests pass").
   objection: It was never run on the real index, as the report says itself. The benchmark round trip calls decode_blocks, which goes through BicPfor32SbdDir's whole-term path and not through read_superblock or its maximum() function. The tests use synthetic lists of at most 600*128 = 76,800 documents, against 8,841,823 real ones. So the "yes" rows validate the stored bytes and directory fields, not the windowed reader.
   would settle it: read_superblock compared with the full decode for every j on all terms, or a large sample including the longest lists.
   severity: medium
4. claim: A read uses only the directory, at most two position frames, the needed value chunks and one maxima chunk.
   objection: It does more than that. b.values() (bic_pfor32_sbd_dir.rs) parses the last frame's length prefix to find where the value headers start, so every read makes a dependent load of the term's last directory entry and then a distant part of the block stream. maximum() also reads m from the end of the superblock stream and sums up to 7 width nibbles. Both assume the term's start and length are known from a dictionary that is excluded from the bytes.
   would settle it: List every load in the read path. Either store the value-area offset (4 bytes per term, about 0.11 MB) or state the extra touch.
   severity: medium
5. claim: Totals equal the prediction to the byte, so the experiment succeeded.
   objection: The prediction is the sum of two measured results (the 20261216-07 streams plus the 20261216-06 directory). A match shows the append code is right and adds no new size information. The notebook had already estimated 2,763.8 / 2,726.5 / 2,692.6 MB.
   would settle it: Nothing to run. Record it as confirmation of arithmetic, not as a finding.
   severity: low
6. claim: The directory costs +195.1 / +193.3 / +191.9 MB.
   objection: That is the cost of a deliberately naive directory: raw u32 fields, with last_doc duplicating a frame varint. It is an upper bound for this design, not the price of random access.
   would settle it: A delta-coded or sampled directory measured. Until then, write "at most".
   severity: low
7. claim: Dense SIMDBP is 14.2 / 13.7 / 13.5 times as large.
   objection: Dense one-row-per-term SIMDBP at block size 1 mostly stores zeros and is not the layout behind Parker's 5.5-6 GB figure. It also has O(1) locate. The ratio overstates the method's advantage.
   would settle it: Quote pef and t56_bitmap beside it and label the ratio as size only.
   severity: low

