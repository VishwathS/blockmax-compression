OBJECTIONS 20261226-03
1. claim: bp128_skip (3.645 GB) is the ordinary compressed inverted index, the plain reference for judging the other layouts.
   objection: It is a weak baseline. Its document level is 3,013,989,921 B, about 16.1 bits per posting. Lab PEF uses about 14.1, OptPFD with patched values 13.0, and BIC with patched values 12.2 (blocks= of the measured rows). It has no patching, so one large gap widens 127 others, and each block carries a 10-byte skip entry with two raw u32 fields. The total also includes a 631 MB superblock level. Using it for open question 10b would make every other layout look better than against a competent index.
   would settle it: Call it "unpatched BP128 with skips". Do not use it as the inverted-index reference until a patched (OptPFD or SIMD-PFOR) row with a comparable reader exists.
   severity: high
2. claim: It misses the time target at C (1.172 x).
   objection: C is 304.96 us against a 1.16 x borderline limit of 301.9 us, about 1 % over the band, while builds drift about 6 % and SIMDBP was not re-timed. This is not a clear fail at C. The A miss (1.665 x) is clear.
   would settle it: Same-session alternating runs with dense SIMDBP; meanwhile write "C borderline, A fails".
   severity: medium
3. claim: Block-of-128 decoding is why superblock reads take 637 / 235 us.
   objection: The cause was not isolated, and the reader has avoidable costs. Each short tail block, which includes every term under 128 postings, goes through scalar unpack_stream, which zeroes and copies a 520-byte buffer twice (gaps and values). Values are unpacked for the whole block even if nothing falls in the superblock. A read can decode a following block it does not need. BitPacker4x is 4-lane, not AVX2.
   would settle it: A profile or counters: share of time and of decodes in short blocks, and empty follow-on decodes.
   severity: medium
4. claim: The second-round bar is not met, so the block-codec family does not continue.
   objection: One unpatched variant with an untuned tail path does not test the family. Patching, smaller skip entries or 64-posting blocks could plausibly move it several hundred MB (the OptPFD row's document level is about 580 MB smaller).
   would settle it: State that only this variant failed the bar.
   severity: low
5. claim: 5.5 % larger and 2.18 x / 1.69 x slower than sb_containers_simd.
   objection: The times come from a different build and run, and the container reader was hand-tuned with AVX2 for documents, while this one relies on a library unpacker plus scalar code. The size comparison is fair; the time factors are reader-dependent.
   would settle it: Same-session timing, with the reader difference stated beside the factors.
   severity: low
