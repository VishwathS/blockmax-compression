OBJECTIONS 20261226-05
1. claim: pfor128_skip is a "fairer inverted-index reference" (3.249 GB, 787 / 330 us).
   objection: 631,019,080 B (19 % of the total) is a BMP-style superblock level per 64 documents that an ordinary inverted index would not carry. The document level alone is 2,617,818,483 B (13.96 bits per posting). The skip entries are raw 4+4+1+1 bytes, and only one codec variant was tried. So this is an upper bound for an inverted index inside this interface, not the inverted-index size to set beside Parker's 1.5-2 GB or to judge other layouts against.
   would settle it: report blocks= and superblocks= apart wherever it is cited, call it "patched blocks plus our superblock level", or measure an index with per-block maxima only.
   severity: high
2. claim: it misses the time target (1.85 x at A, 1.27 x at C), so patched inverted blocks are slow.
   objection: The replay asks for one superblock's window at a time, which decodes a whole 128-posting block to return a few postings. An inverted index would be searched with cursors (MaxScore or BMW), not this access pattern. The reader is also untuned in places: scalar exception patching, scalar short blocks, and unpack then a separate gap sum. The number says nothing about the search latency of an inverted index.
   would settle it: limit the claim to "superblock-window reads in lab replay with this reader"; an end-to-end or cursor-based measurement for anything wider.
   severity: high
3. claim: against bp128_skip, 10.9 % smaller but 11.1 % (A) and 8.2 % (C) slower.
   objection: The time difference cannot be assigned to patching. The unpack and prefix-sum path changed (separate SSE2 sum instead of the crate's combined one) and the short-block reader changed. The two runs are also from different builds hours apart (00:35 vs 04:01), and 8 % is close to the 6 % build noise. The report admits the first point; the NOTEBOOK must not turn it into "patching costs about 10 %".
   would settle it: both formats in one binary and session, with bp128_skip using the same unpack-then-sum path.
   severity: medium
4. claim: predictions met.
   objection: Size (3.249 vs 3.23 GB) is close, but the times are 16 % (A, 787 vs 680 us) and 12 % (C, 330 vs 295 us) worse than the point predictions, only inside wide ranges. The extra cost is unexplained: no share of time in exceptions, gap sum, short blocks or second-block decodes. It is not yet a finding about the mechanism.
   would settle it: a profile or counters for blocks decoded per read and exceptions per block.
   severity: low
5. claim: "Unfinished: nothing in the task."
   objection: The queue said existing format files stay unedited and private helpers are copied. The commit edits src/bs1/formats/bp128_skip.rs, making push_stream, offset and encode_superblocks pub(crate). The diff changes visibility only, so no bytes or times of bp128_skip are affected, but the report does not mention it.
   would settle it: note the deviation in the decision.
   severity: low

