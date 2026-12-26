OBJECTIONS 20261226-10
1. claim: Simple16 is much slower than patched gaps (A 1169 vs 787 us, C 456 vs 330 us).
   objection: This compares two readers as much as two codecs. The s16 reader decodes gaps word by word in scalar code with a 16-way match (s16_pfor128_skip.rs, unpack_gaps). pfor128_skip unpacks full blocks with BitPacker4x SIMD. No SIMD or table-driven Simple16 decoder was tried and nothing was profiled, although open question 38 says a layout is not ranked on time until its reader has had similar tuning. The miss against SIMDBP (2.75x / 1.75x) holds for this reader only.
   would settle it: Time gap decoding alone for both on the same blocks, or tune the s16 reader, with pfor128_skip in the same session.
   severity: medium
2. claim: "Simple16 gaps beat patched gaps instead of losing to them" (document level -62.1 MB).
   objection: Only 50,346,605 B is the codec, about 0.27 bits per posting or 1.5 % of the 64/1 total. The other 11,740,764 B is the shorter skip entry. The opponent is one particular patched container (byte-aligned parts, 2-byte exception header, one byte per exception position; pfor128_skip.rs push_part), so this does not show that Simple16 beats patched coding in general. The size fell below the predicted range (3.187 vs 3.23-3.47 GB), and the hypothesised reason (short dense runs) has no counter behind it.
   would settle it: Gap bytes alone for both codecs, plus words per layout or gaps per word, and a comparison with the OptPFD lab coder on the same gaps. Until then, say "beats our pfor128_skip gap container".
   severity: medium
3. claim: This row gives Parker's Simple16 its test at block size 1.
   objection: It tests Simple16 on document gaps only, inside blocks of 128 with patched values and our superblock level (631 MB of the 3.187 GB at 64/1). It is not a whole inverted-index or Simple16 reference. It is also not competitive with the smallest fitting layout: +101 MB at 64/1, +124 MB at 32/1, +81 MB at 128/1, and about 2.9x its A time (1169 vs 397 us, separate builds). Only 64/1 was timed.
   would settle it: Label it "Simple16 gaps in pfor128_skip", quote the document level (13.6 bits per posting) separately, and make no time claim for 32/1 or 128/1.
   severity: low
4. claim: Simple16 is presented as "Parker named it", with no literature source.
   objection: It is a published codec (Zhang, Long and Suel 2008, extending Simple-9 of Anh and Moffat 2005). The entry should cite it alongside Parker's suggestion.
   would settle it: Add the citation to the catalogue row.
   severity: low

