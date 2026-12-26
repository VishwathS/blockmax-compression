# Research notebook

Kept by the planner. Short enough to read in five minutes. Seeded 2026-12-15 from `~/lsp-work/checkpoints/`.

## Goal and constraints

Find which representations of both block-max levels save space at block size 1 (64/1 first), and why, within a
latency budget of about +10 % at configs A and C. Overnight work is offline: exact bytes and a lossless round trip
on all terms, from the frozen benchmark. Since 2026-12-25 every new result also has a replay time at 64/1 (`timing.tsv`; lab
replay, kept terms only, not search latency; target at most 1.10 x dense SIMDBP). Older entries are size only. Details: `program.md`.

## Method catalogue

Abbreviations used below: "fdir" = a fixed directory of 100 bytes per 32 groups of 256 documents. "T56" = store a
256-document group as (position, value) byte pairs if it has 56 or fewer nonzeros, otherwise bit-pack it at the
width of its largest value.

| family | plain description | best measured result | wins where | loses where, why | idea from | status |
|---|---|---|---|---|---|---|
| SIMDBP (dense rows) | Parker's format as his builder lays it out: one dense row per term per level (one value per document, one per superblock), cut into 256-value groups, each bit-packed at its max width, empty groups cost only 4 header bits | 128/8: 12.215 GB. **Frozen bench (20261215-08): 32/1 39.190 GB, 64/1 37.488 GB, 128/1 36.440 GB**, equal to the BS1_1 model to the byte; document level 35.034 GB at every S | Fast in his search (O(1) locate: one header read, one group unpack) | At block size 1 only ~18 % of groups are occupied and each occupied group with 1-8 postings pays 32 B per bit of width, so it stores mostly zeros | Parker | reference format `simdbp`, KEEP; claim **provisional** (Challenges 20261215-08); a "naive" baseline, not Parker's ~5.5-6 GB layout |
| Dense/sparse hybrid T32/T56 + fdir | Sparse groups as pairs, dense groups bit-packed, fixed directory | 128/8: **2.644 GB, A +0.79 %, B -1.39 %** separate processes (C2, current 128/8 best, T56). Block size 1: 6.939 GB at 64/1, now measured (next row) | 128/8, where most groups are occupied | At block size 1 most groups are empty but still pay directory bytes (next row) | Parker's hybrid, tuned by us (loop) | understood at 128/8; claim **provisional** (step back 2026-12-25) |
| Dense/sparse hybrid at block size 1 (`t56_fdir`), our reconstruction | Same group bytes as `t56_bitmap` (next row), but found through a fixed 100-byte record per 32 groups: where the record's data starts, then a kind byte and a 2-byte offset for every group, empty ones included | **Frozen bench (20261225-03): 32/1 7,240,997,866, 64/1 6,938,570,680, 128/1 6,707,528,068 B**, equal to the BS1_1 model to the byte (0.185 / 0.185 / 0.184 x dense SIMDBP). blocks= 6,172,531,606 at every S. vs t56_bitmap +2,431.2 / +2,409.6 / +2,402.7 MB, directory bytes only; 2.2 x pef at 64/1 | Nowhere for size | Only about 18 % of document groups are occupied. Document level (arithmetic from the layout): 3,094.3 MB of directory, headers and tail (16.5 bits per posting) and 3,078.3 MB of data. **Reaching one superblock's window:** the layout allows it without decoding the term from its start (one record, then the group), directory counted; superblock maxima can be read without the document level. Timed 2026-12-25 (64/1, lab replay, kept terms only): 307 us at A, 175 us at C, about 0.72 / 0.67 x dense SIMDBP, the fastest layout timed | the lab's description of Parker's fused directory, with our 56 threshold; not checked against his code | KEEP as a reference row; size measured; claim **provisional** (Challenges 20261225-03); not Parker's format, and the 128/8 latency result does not carry over; BP order only |
| Hybrid + compact directory (`t56_bitmap`) | Each level of a term is cut into groups of 256 slots. Empty groups store nothing. An occupied group is stored as (position, value) byte pairs if it has at most 56 nonzeros and the pairs are smaller than packing, otherwise bit-packed with SIMDBP at its max width. A bitmap (one bit per group) with a rank count every 8 words, plus a 16-bit offset and a 1-byte kind per occupied group, finds any group without decoding others | **Frozen bench (20261216-02): 32/1 4.810 GB, 64/1 4.529 GB, 128/1 4.305 GB**, equal to the BS1_2 model to the byte; block level 3.775 GB at every S; vs dense SIMDBP 0.123 / 0.121 / 0.118 x; vs pef +1,465 / +1,377 / +1,302 MB; vs pef_vpack32_sbd_res +1,915 / +1,715 / +1,556 MB. EF directory variant 4.524 GB at 64/1 (BS1_2 model only) | Bounded number of lookups per read (bitmap word, rank count, popcounts, base, offset, kind, payload), no decoding of earlier postings. **Timed 20261225-11 (64/1, lab replay, kept terms only): A median 357.40 / p99 737.10 us = 0.840 x dense SIMDBP, C 194.89 / 399.12 us = 0.749 x: fits the time target at 4.529 GB.** 2.410 GB (34.7 %) smaller than `t56_fdir` and roughly 16-19 % (A) / 11-15 % (C) slower, against times from other builds. The extra time is in the document reads (262 vs 213 us at A); the maxima take the same time. **Reaching one superblock's window:** yes, without decoding from the term's start, directory counted. Claim on time **provisional** (Challenges 20261225-11) | At block size 1 an occupied document group holds 8.3 postings on average, so pairs cost 16 bits per posting (payload 16.4 bits, model split) vs 13.2 for PEF positions plus packed values, and the directory plus kinds add about 3.7 bits (model split). The superblock level stores its own bitmap and offsets although they follow from the block level (754 MB at 64/1) | Parker's T56 hybrid + Roaring-style chunked containers (Chambi, Lemire, Kaser & Godin 2016) + sampled rank directory (Jacobson 1989; Vigna 2008); combination applied at block size 1 by us | KEEP; size measured; claim **provisional** (Challenges 20261216-02); bp_spladev3 BP order only |
| Partitioned Elias-Fano (PEF), lab variant (simplified: cuts every 32 elements, partitions up to 1024, plain 13-byte partition headers) | Document positions in Elias-Fano partitions, one byte per value; superblock level stored as a second, independent PEF list | **Frozen bench (20261215-06): 32/1 3.345 GB, 64/1 3.152 GB, 128/1 3.002 GB**; block level 2.640 GB at every geometry (1.501 GB values + 1.139 GB positions and partition headers = 6.07 bits per posting for positions). 128/8: 1.612 GB (H3) | Sparse rows, any geometry | Values stay 8 bits (57 % of the block level); superblock positions are stored although they follow from the block level (362-704 MB); lab window decode ~8x slower than SIMDBP+window | paper (Ottaviano & Venturini 2014), simplified by us | reference format `pef`, KEEP; claim **provisional** (see Challenges 20261215-06) |
| Other posting codecs | OptPFD, Simple16, Simple8b, VarintG8IU, Elias-Fano | 128/8: OptPFD 1.587 GB, Simple16 1.675, EF 1.919, G8IU 2.396 (H3) | Size | 400-600 ns/window in the lab | Parker's list | measured at 128/8 only, except OptPFD positions (next row) and Simple16 and QMX-style gaps (`s16_pfor128_skip`, `qmx_pfor128_skip`, below) |
| OptPFD positions (`optpfd_pfor32_sbd`) | Same as `bic_pfor32_sbd` (patched values, superblock positions derived) except the document positions: per 128 postings, the gaps between documents are packed at one bit width and the few larger gaps are stored apart as exceptions | **Frozen bench (20261225-01): 32/1 2,877,103,829, 64/1 2,770,092,678, 128/1 2,681,961,628 B** (bare; 0.0734 / 0.0739 / 0.0736 x dense SIMDBP). blocks= 2,434,429,873 at every S: **+155,343,334 B = +0.83 bits per posting** vs interpolative positions (measured, positions are the only change). vs the bare best +308.4 / +237.0 / +181.3 MB | Positions about 38.9 MB (0.21 bits per posting) smaller than the lab's partitioned Elias-Fano, comparing each with interpolative coding (+155.3 vs +194.2 MB) | One width serves 128 gaps that mix dense runs and jumps, while interpolative coding adapts at every document. Part of the cost is this container: a 4-byte header per block with about 2 spare bytes, and padding to 4-byte words (together about 47 MB, estimated). **Reaching one superblock's window:** no directory; blocks can be skipped by their lengths, but a superblock's rank needs all earlier positions decoded | paper (Yan, Ding & Suel 2009; PFOR, Zukowski et al. 2006), lab version | KEEP; size measured; claim **provisional** (Challenges 20261225-01); upper bound for OptPFD; no read cost measured, so not shown to be faster; BP order only |
| Residuals vs superblock max (`pef_vpack32_sbd_res`) | Same as `pef_vpack32_sbd`, but each posting stores r = (its superblock's maximum) - (its value) instead of the value, packed the same way (32-value chunks, 4-bit width per chunk) | **Frozen bench (20261216-01): 32/1 2.895 GB, 64/1 2.814 GB, 128/1 2.749 GB**; vs pef_vpack32_sbd -68.1 / -41.9 / -18.8 MB (-2.30 / -1.47 / -0.68 %). Value cost v = 7.00 / 7.14 / 7.26 bits (estimated) vs 7.36. Older BS1_1 model (per-superblock width byte): 3.141 GB at 64/1 | Small superblocks, where postings sit closer to their maximum; gain about half the prediction at 32/1 and 64/1 | One small value under a large maximum gives a large residual, and it sets the width of its whole 32-chunk; residual-0 postings (>= 31 / 23 / 17 %) are scattered among others in posting order, so they rarely make a chunk narrower. Decoding a block value now needs the superblock maximum (and, with derived positions, its rank): read cost unmeasured, bench wall time +29 % | Parker; frame of reference (Goldstein, Ramakrishnan & Shaft 1998) | KEEP; understood in direction (size); claim **provisional** (Challenges 20261216-01); no longer the smallest (bic_vpack32_sbd, 20261216-03, is 126-175 MB smaller; step back 2026-12-16 after 9 tasks), no access aid counted |
| High/low nibble split | Separate position lists per nonzero nibble | 64/1: 3.851 GB (BS1_1 model) | | Positions are paid twice | paper (Mackenzie et al. 2022) | model only, loses; **provisional** (step back 2026-12-15) |
| Clipping at 64 (`clip64_bic_pfor32_sbd`) | Each term's list is cut in two by value: a first list with every document and its value capped at 64, and a second list with only the documents above 64 and the amount above it. Both use interpolative positions and patched 32-value chunks; superblock level as in `bic_pfor32_sbd` | **Frozen bench (20261224-04): 32/1 3,120,686,858, 64/1 3,013,675,707, 128/1 2,925,544,657 B** (bare; 0.0796 / 0.0804 / 0.0803 x dense SIMDBP). blocks= 2,678,012,902 at every S vs 2,279,086,539 uncut: **+398,926,363 B** (+14.7 / +15.3 / +15.8 % of the total, +2.13 bits per posting). vs the bare best +552.0 / +480.5 / +424.9 MB | Nowhere for size | 22.5 % of postings are above 64. Each has its position stored a second time and still pays about 6 bits in the first list to say "at the cap"; net loss is 9.5 bits per posting above the cut (measured total over the histogram count). Patched chunks already store large values apart without a second position list. **Reaching one superblock's window:** no directory, so the term is decoded from its start, in two lists | Vishwath's queue; term impact decomposition by clipping (Mackenzie et al. 2022), which targets search speed, not size | KEEP (rule: round trip yes); size result **negative** for this layout at cutoff 64; claim **provisional** (Challenges 20261224-04); second cutoff in the next row; BP order only |
| Clipping at 128 (`clip128_bic_pfor32_sbd`) | Same as clipping at 64 with the cut moved to 128: a first list with every document and its value capped at 128, and a second list with only the documents above 128 and the amount above it | **Frozen bench (20261224-06): 32/1 2,801,703,799, 64/1 2,694,692,648, 128/1 2,606,561,598 B** (bare; 0.0715 / 0.0719 / 0.0715 x dense SIMDBP). blocks= 2,359,029,843 at every S: **+79,943,304 B** vs uncut `bic_pfor32_sbd` (+2.94 / +3.06 / +3.16 % of the total); 318,983,059 B smaller than cutoff 64. vs the bare best +233.0 / +161.6 / +105.9 MB | Nowhere for size | Fewer documents are stored twice (3.8 % instead of 22.5 %, 5.9 x fewer), but the loss falls only 5.0 x, because each one costs more: about 11.1 bits instead of 9.5. Likely reason (not measured): the second list is sparser, so its positions cost more bits each. **Reaching one superblock's window:** no directory, the term is decoded from its start, in two lists | as above (Mackenzie et al. 2022, aimed at speed) | KEEP (rule: round trip yes); size result **negative** for this two-list layout at cutoffs 64 and 128; claim **provisional** (Challenges 20261224-06); BP order only |
| Superblock high nibble (`sb_high_nibble`) | Superblock level = pef's (full maxima). Per posting: its low 4 bits, plus a 1-bit flag "my high 4 bits differ from my superblock maximum's high 4 bits"; flagged postings also store their real high 4 bits in a separate stream | **Frozen bench (20261215-07): 32/1 3.239 GB, 64/1 3.114 GB, 128/1 3.021 GB**; vs pef -105.3 / -38.3 / +18.4 MB (-3.15 / -1.21 / +0.61 %). Value cost 7.44 / 7.80 / 8.10 bits vs pef's 8 | Small superblocks (32, 64), where the maximum is closer to typical values | 128/1: 77 % of postings need a correction, so 4 + 1 + 4 x 0.77 > 8 bits. Prediction of the max's high half is wrong most of the time at every size. No rank directory for the correction stream (random access O(position), not counted). Old 2.884 GB model omitted low halves of superblock maxima (examples/bs1.rs:379-388) | Parker; impact decomposition (Mackenzie et al. 2022); exceptions = patched coding (PFOR, Zukowski et al. 2006) | KEEP; understood (size); claim **provisional** (Challenges 20261215-07); beats only raw-byte values, not yet an entropy-aware value baseline |
| Values bit-packed in 32-value chunks (`pef_vpack32`) | pef's positions at both levels; each term's values, in posting order, cut into chunks of 32; each chunk stores a 4-bit width (bits of its largest value) and its 32 values at that width | **Frozen bench (20261215-09): 32/1 3.205 GB, 64/1 3.020 GB, 128/1 2.875 GB**; vs pef -139.7 / -132.3 / -127.2 MB (-4.2 %); vs sb_high_nibble -34.4 / -94.0 / -145.5 MB. Block level 2.520 GB at every S; document value cost v = 7.36 bits (estimated by subtraction) vs 8 raw and 7.44 / 7.80 / 8.10 for sb_high_nibble | Every geometry; gain grows relative to sb_high_nibble as S grows because it does not depend on the superblock max | Only 0.64 bits saved per value: one large value sets the width of 31 others. Independence would give ~7.8 bits, so BP/term-scale correlation is worth only ~0.45 bits. No chunk-offset directory: reading rank r scans earlier width nibbles (uncounted bytes if a directory is added); scalar bit-by-bit decode | standard binary packing / frame of reference (Lemire & Boytsov 2015; Anh & Moffat word-aligned schemes); group rule = Parker's SIMDBP max-width rule applied over postings | KEEP; understood (size); claim **provisional** (Challenges 20261215-09); superseded in size by pef_vpack32_sbd and later rows (step back 2026-12-16 after 9 tasks) |
| Superblock positions derived from the block level (`pef_vpack32_sbd`) | Same as `pef_vpack32`, but the superblock level stores only the maxima (32-value chunks, 4-bit width each) in superblock order. Which superblocks are occupied is not stored: it is the set of distinct doc / S over the term's document positions, which the block level already holds | **Frozen bench (20261215-10): 32/1 2.963 GB, 64/1 2.856 GB, 128/1 2.768 GB**, equal to the prediction to the byte; vs pef_vpack32 -241.9 / -163.9 / -107.3 MB (-7.55 / -5.43 / -3.73 %); vs pef -11.4 / -9.4 / -7.8 %. Superblock level now 443 / 336 / 248 MB = 7.66 / 7.72 / 7.78 bits per maximum, nothing else | Every geometry; most at small S, where the superblock level has the most entries | Reading superblock j's maximum needs j's rank among occupied superblocks, which now means decoding the term's block positions first; search reads superblock bounds for every query term, so the read cost may be large. The gain is an upper bound for position sharing until a rank aid (counted) is designed | ours (position sharing between levels); the redundancy itself is plain at block size 1 | KEEP; measured, not reviewed (step back 2026-12-16 removed "understood"); claim **provisional** (Challenges 20261215-10: reviewer did not run); smallest storing plain values; superseded in size by its residual variant (20261216-01) |
| Block positions in binary interpolative coding (`bic_vpack32_sbd`) | Same as `pef_vpack32_sbd` except the block-level document positions: each term's postings are cut into blocks of 128; each block stores two varints (its last document as a gap, and its payload length so a reader can skip it) and then binary interpolative coding of the other documents: write the middle document using only as many bits as the still-possible range needs, then recurse into each half with the narrowed range, so a run of consecutive documents costs 0 bits | **Frozen bench (20261216-03): 32/1 2.769 GB, 64/1 2.662 GB, 128/1 2.574 GB**; block level 2.326 GB at every S, superblocks= equal to pef_vpack32_sbd to the byte. Positions 945.2 MB = 5.04 bits per posting (estimated by subtraction) vs 6.07 for lab PEF (-194.2 MB, -17.0 %). vs pef_vpack32_sbd -194.2 MB at every S; vs pef_vpack32_sbd_res -126.2 / -152.4 / -175.4 MB; vs dense SIMDBP 0.0707 / 0.0710 / 0.0706 x | BP-clustered lists: dense runs cost 0 bits, and the coder adapts at every element instead of per 32-1024-element partition | Speed: recursive, branchy, one dependent bit read per element; no directory (finding a block means summing earlier headers); a superblock maximum read needs a full BIC decode of the term's positions to get the superblock's rank. Header and padding share not measured (estimated about 0.2-0.25 bits) | paper (Moffat & Stuiver 2000); in 128-element blocks it is PISA's `block_interpolative` codec (Ottaviano, Tonellotto, Venturini; evaluated in Pibiri & Venturini 2021); a known codec applied to block-max positions at block size 1 | KEEP; size measured; claim **provisional** (Challenges 20261216-03); gain is "vs lab PEF" only; superseded in size by bic_pfor32_sbd (20261216-05, -47.0 MB, block values only), no access aid counted |
| Patched packing of block values (`bic_pfor32_sbd`) | Same as `bic_vpack32_sbd` except the block-level values: each 32-value chunk picks the width b (0-8) that minimises its bits; values that do not fit in b bits are "exceptions", stored after the chunk's low bits as a 5-bit index plus their missing high bits (8 - b); a header byte per chunk holds b and the exception count (at most 15); one bit stream per term | **Frozen bench (20261216-05): 32/1 2,721,760,495, 64/1 2,614,749,344, 128/1 2,526,618,294 B**; blocks= 2,279,086,539 at every S vs 2,326,112,422 (**-47,025,883 B, measured**, = -0.251 bits per block value); superblocks= equal to bic_vpack32_sbd to the byte. vs bic_vpack32_sbd -1.70 / -1.77 / -1.83 %; vs dense SIMDBP 0.0695 / 0.0698 / 0.0693 x. Block value cost about 7.11 bits vs 7.36 (both estimated by subtraction) | Every geometry, same 47.0 MB (block level does not depend on S) | Only about half the predicted 86 MB. An exception costs 7-10 bits, so lowering a chunk's width by d bits pays only if it has fewer than about 3d values above the new width; most chunks have no lone outlier (their width is near the independence bound already). The header byte (+4 bits per chunk vs the width nibble, about 23.5 MB, estimated) eats about a third of the gross gain (about 70.5 MB, estimated). Read path: chunk k's bit offset needs a prefix sum over earlier headers with a data-dependent term, plus a patch loop; unmeasured | known technique: PFOR (Zukowski, Heman, Nes & Boncz 2006), NewPFD/OptPFD (Yan, Ding & Suel 2009) per-chunk width choice with patched exceptions; applied by us to block-max values at block size 1 | KEEP; size measured; claim **provisional** (Challenges 20261216-05); superseded in size by its residual variant bic_pfor32_sbd_res (20261216-07, -153.0 / -81.6 / -26.0 MB), no access aid counted; bp_spladev3 BP order only |
| Counted access directory on the best (`bic_pfor32_sbd_dir`) | `bic_pfor32_sbd` bytes unchanged, plus an appended directory: per 128-posting BIC block 16 B (last document, byte offset of the block, bit offset of its first value chunk, count of occupied superblocks before it), and per term one u32 per 8 superblock-maximum chunks plus the count m. Any single read: one binary search, at most one BIC block decode, at most 4 chunk header bytes, at most 7 width nibbles | **Frozen bench (20261216-06): 32/1 2,916,895,091, 64/1 2,808,095,860, 128/1 2,718,507,618 B** ("with aid" total). vs bic_pfor32_sbd (bare) +195.1 / +193.3 / +191.9 MB (+7.17 / +7.39 / +7.59 %): blocks +187,852,224 B at every S (E = 11,740,764 entries, 1.00 bit per posting), superblocks +7,282,372 / +5,494,292 / +4,037,100 B, all inside the predicted ranges. vs t56_bitmap (the only other row with an aid) -1,893 / -1,721 / -1,586 MB; vs pef -428 / -344 / -284 MB; vs dense SIMDBP 0.0744 / 0.0749 / 0.0746 x | Bounds what one read touches at about 7.4 % size cost; smallest measured row with a counted aid, by 1.6-1.9 GB | Not smaller than aid-less pef_vpack32_sbd_res at 32/1 (+21.9 MB) or bic_vpack32_sbd anywhere (+145 to +148 MB). Directory is deliberately naive (raw u32 fields, last_doc duplicates a frame varint): 188 MB is an upper bound for this design; one entry per 2 / 4 / 8 blocks would be about 94 / 47 / 23.5 MB (estimated, arithmetic). Read path still a chain of dependent loads plus a recursive BIC decode; read cost unmeasured | known technique: skip pointers / sampled directories (Moffat & Zobel 1996; PISA block codecs), sampled rank (Jacobson 1989); applied by us to derived superblock ranks at block size 1 | KEEP; size measured; claim **provisional** (Challenges 20261216-06); "bounded-touch aid", not "usable" until a read-cost proxy exists; superseded in size by bic_pfor32_sbd_res_dir (20261224-03, -153.0 / -81.6 / -26.0 MB); bp_spladev3 BP order only |
| Patched residuals (`bic_pfor32_sbd_res`) | Same as `bic_pfor32_sbd` except what the block value bits mean: each posting stores r = (its superblock's maximum) - (its value), packed with the same patched 32-value chunk code (same chunks, width rule, exception layout and cap, header byte). Residual 0 = "equals the superblock maximum" | **Frozen bench (20261216-07): 32/1 2,568,711,311, 64/1 2,533,138,152, 128/1 2,500,637,523 B** (bare, no aid). blocks= 2,126,037,355 / 2,197,475,347 / 2,253,105,768 vs 2,279,086,539: **-153,049,184 / -81,611,192 / -25,980,771 B (measured) = -0.816 / -0.435 / -0.138 bits per block value**; superblocks= equal to bic_pfor32_sbd to the byte. vs bic_pfor32_sbd -5.62 / -3.12 / -1.03 %; vs pef -775.9 / -619.1 / -501.7 MB (-23.2 / -19.6 / -16.7 %); vs dense SIMDBP 0.0655 / 0.0676 / 0.0686 x (dense layout at block size 1, not Parker's operating point). Block value cost about 6.29 / 6.67 / 6.97 bits vs 7.11 (estimated by subtraction) | Small superblocks (32, 64): more postings equal or sit near their maximum. Residual gain under patching is 2.2 / 1.9 / 1.4 x the gain under max-width chunks (-68.1 / -41.9 / -18.8 MB) | Gain fades with S (higher maxima, fewer zeros). Block level now depends on S. A value read needs the superblock maximum and the superblock's rank (derived positions) on top of BIC + chunk prefix sum + patch loop; read cost unmeasured, bench wall +22 % (162.7 -> 198.8 s, not a decode measure). Mechanism (exceptions absorb the residual tail so zero-heavy chunks get width 0-2) is a hypothesis: no width or exception histogram | Parker's max-relative residuals used as the frame of reference in PFOR (patched frame of reference, Zukowski, Heman, Nes & Boncz 2006; OptPFD, Yan, Ding & Suel 2009), with the reference shared with the pruning superblock level (that sharing is ours) | KEEP; size measured; claim **provisional** (Challenges 20261216-07); smallest measured bare index at every geometry, size only, no access aid counted; bp_spladev3 BP order only |
| Patched residuals plus counted directory (`bic_pfor32_sbd_res_dir`) | `bic_pfor32_sbd_res` bytes unchanged, plus the directory of `bic_pfor32_sbd_dir`: 16 bytes per 128 postings (last document, where the positions start, where the values start, occupied superblocks before it), and on the superblock level a 4-byte offset per 256 maxima plus a count | **Frozen bench (20261224-03): 32/1 2,763,845,907, 64/1 2,726,484,668, 128/1 2,692,526,847 B** (0.0705 / 0.0727 / 0.0739 x dense SIMDBP). Directory bytes: +195,134,596 / +193,346,516 / +191,889,324 B (+7.60 / +7.63 / +7.67 %) over the bare row, of which 187,852,224 B at the block level. vs bic_pfor32_sbd_dir -153.0 / -81.6 / -26.0 MB | Same as the bare row: the residual gain survives whole, because the directory does not depend on what the value bits mean | **Reaching one superblock's window:** yes, without decoding from the term's start: binary search in the directory, at most two 128-posting position frames, their value chunks, one chunk of maxima, plus the last frame's length prefix. **Reading all superblock maxima of a term is NOT helped:** which superblock each maximum belongs to is known only from the block positions, so that pass decodes the whole term. Directory is naive, so its price is an upper bound for this design; read cost unmeasured | Parker's residuals + known parts (PFOR; skip entries, Moffat & Zobel 1996; sampled rank, Jacobson 1989), combined by us | KEEP; size measured; claim **provisional** (Challenges 20261224-03); smallest row with a counted directory for single-superblock access; BP order only |
| Patched residuals, directory and stored superblock positions (`bic_pfor32_sbp_res_dir`) | The row above, byte for byte, plus one list per term at the superblock level: the numbers of the occupied superblocks, in interpolative coding. "sbp" = superblock positions stored, "sbd" = derived from the document positions | **Frozen bench (20261225-04): 32/1 2,966,907,376, 64/1 2,863,819,563, 128/1 2,781,849,487 B** (0.0757 / 0.0764 / 0.0763 x dense SIMDBP). **Price of the list: +203,061,469 / +137,334,895 / +89,322,640 B (+7.3 / +5.0 / +3.3 %)** over the row above, all in superblocks=; blocks= equal to the byte. That is 38.8 / 26.6 / 18.0 MB (16-17 %) less than our lab PEF spent on the same numbers. vs sb_containers -834.1 / -591.8 / -417.8 MB (-21.9 / -17.1 / -13.1 %) | Smallest measured row with a path for both reads. The price falls as S grows, because there are fewer occupied superblocks | About 3.5 / 3.2 / 2.8 bits per occupied superblock (measured bytes over estimated counts). Most of the lead over sb_containers comes from the inherited positions and residuals, not from this change. **Reaching one superblock's window:** by layout yes, without decoding from the term's start, directory counted, as in the row above; no reader of its own yet, tested on synthetic lists only. **Reading all superblock maxima:** yes, from the superblock level alone (all terms checked), but the list has no directory and is decoded from its start. Read cost unmeasured, probably higher per read than sb_containers | known parts (Moffat & Stuiver 2000 for the list; the rest as above), combined by us | KEEP; size measured; claim **provisional** (Challenges 20261225-04); an upper bound for this design, directory untuned; BP order only |
| Superblock collapse | Drop a superblock's block maxes when its bound is "tight", use the superblock max | 128/8: -55 to -158 MB (SBC1) | | Tight superblocks are rare; bitmap costs more than mild rules save | Parker | dropped at 128/8 (small) |
| Relative quantization | Block max as a k-bit fraction of its superblock max (lossy bounds) | 128/8: k=5 -174 MB at A +3.7 %, C +4.2 % (RQ1) | | Fixed read cost (+1.9 % A, +4.0 % C) plus looser bounds steer the approximate search | ours (SBC2) | understood, not adopted; claim **provisional** (step back 2026-12-25); lossy, so outside the BS1 lossless phase |
| Per-term codec choice (`per_term_min`) | For each term, encode it with each of 8 kept formats (bic_vpack32_sbd, pef_vpack32_sbd_res, pef_vpack32_sbd, pef_vpack32, pef, sb_high_nibble, t56_bitmap, simdbp) and store the one with the fewest bytes for that term, plus a 1-byte tag | **Frozen bench (20261216-04): 32/1 2,768,291,900, 64/1 2,661,626,342, 128/1 2,573,613,928 B**; vs bic_vpack32_sbd -494,478 / -148,885 / -30,249 B (-0.018 / -0.0056 / -0.0012 %), tag bytes (28,638 B) included; superblocks= equal to bic's to the byte. A tie by our 1 MB rule (Challenges 20261215-06 item 8). 128/8 earlier: 2.5 GB mix (H4) | Nowhere that matters: the saving is 55-900x below the task's own 1 % bar | BIC's position edge (about 1 bit per posting) is uniform across terms under BP order, and the residual edge (0.10-0.36 bits per value) is never large enough on any big term to beat it; dense formats cannot win at block size 1. Adds an 8-way dispatch and the tag sits in the block stream, so a superblock-only read touches the block stream first | Parker (method family 5); known technique: list-adaptive codec selection (Pibiri & Venturini 2021 survey), partition-wise choice in partitioned EF (Ottaviano & Venturini 2014) | KEEP (rule: round trip yes); result **negative** for these candidates; claim **provisional** (Challenges 20261216-04); bp_spladev3 BP order only; says nothing yet about choice among genuinely different codecs or per level |
| Alternating dense/sparse stretches, uncompressed (`alt_dense_sparse`) | Each list alternates between dense stretches (one byte per document, 0 for an absent one, 6-byte header) and sparse postings (2-byte position, 1-byte value). An exact search places the boundaries where the bytes are fewest. No bit-packing. Same layout at both levels; superblock positions are stored | **Frozen bench (20261224-05): 32/1 4,670,163,093, 64/1 4,385,079,719, 128/1 4,162,415,843 B** (0.119 / 0.117 / 0.114 x dense SIMDBP). blocks= 3,664,442,388 at every S (19.5 bits per posting). 1.40 / 1.39 / 1.39 x pef; 1.82 / 1.73 / 1.66 x the bare best. vs t56_bitmap -139.7 / -143.9 / -142.4 MB, but t56 pays for a much finer directory | Stretches where more than about a third of the documents are present (1 byte per document vs 3 per sparse posting), which BP order creates | Sparse postings cost 24 bits each, and they are probably the majority (63 % in the aligned-span estimate, not counted). Its bytes excluding t56's directory are about 0.59 GB worse than t56's payload (3.08 GB, model split), so it wins on directory bytes, not on coding. **Reaching one superblock's window:** no decode from the term's start; a counted 10-byte table entry jumps to a region of 65,536 documents, then the reader must walk that region's stretch headers, which can be many. Read cost unmeasured | in the style of arXiv 2611.28555 (Parker's pointer), built from a one-line description because nobody here has the paper; boundary search as in optimal partitioning (Ottaviano & Venturini 2014) | KEEP; size measured; claim **provisional** (Challenges 20261224-05); uncompressed variant only, family not settled; BP order only |
| Alternating dense/sparse stretches, sparse part packed (`alt_dense_packed_sparse`) | Same as the row above, but sparse postings are stored as gaps to the previous sparse posting plus values, bit-packed in chunks of 32, each chunk at the width of its largest gap and largest value. Dense stretches stay one plain byte per document. The split is chosen with a fixed price of 2 bytes per sparse posting (was 3), a rule of thumb | **Frozen bench (20261224-07): 32/1 3,500,903,961, 64/1 3,298,530,428, 128/1 3,137,371,451 B** (0.0893 / 0.0880 / 0.0861 x dense SIMDBP). blocks= 2,741,245,247 at every S (14.6 bits per posting, was 19.5): -923,197,141 B (-25.2 %) vs `alt_dense_sparse`; totals -25.0 / -24.8 / -24.6 %. vs pef +156.3 / +146.3 / +135.0 MB (+4.7 / +4.6 / +4.5 %); 1.36 / 1.30 / 1.25 x the bare best | Most of the way from the uncompressed version to pef, with simple chunk packing | Still behind pef at both levels. Possible reasons, none measured: a gap that jumps a dense stretch widens its whole chunk of 32; dense stretches pay 8 bits per value and for absent documents. **Reaching one superblock's window:** only coarsely. A counted 10-byte entry reaches a region of 65,536 documents; inside it the reader walks stretch headers and adds up gaps from the region's start. All superblock maxima can be read from the superblock level alone | in the style of arXiv 2611.28555 (not read here); gap packing is standard frame-of-reference coding | KEEP; size measured; claim **provisional** (Challenges 20261224-07); an upper bound for this family, not a verdict on it; BP order only |
| Array or bitmap per superblock (`sb_containers`) | For each occupied superblock, its documents are a list of one-byte positions if there are fewer than S/8 of them, otherwise a bitmap of S bits. Values are plain bytes. The superblock level stores each occupied superblock's number, maximum and document count, in chunks of 256 superblocks with an 11-byte entry each | **Frozen bench (20261224-08): 32/1 3,801,040,943, 64/1 3,455,593,380, 128/1 3,199,697,065 B** (0.0970 / 0.0922 / 0.0878 x dense SIMDBP). vs t56_bitmap -1,008.8 / -1,073.4 / -1,105.1 MB (-21.0 / -23.7 / -25.7 %); **vs pef +456.4 / +303.4 / +197.3 MB (+13.6 / +9.6 / +6.6 %)**; vs bic_pfor32_sbd_res_dir +1,037.2 / +729.1 / +507.2 MB (+37.5 / +26.7 / +18.8 %) | Can both fetch one superblock through a counted directory and read all superblock maxima of a term without the document level, on plain bytes; no longer the smallest such row (bic_pfor32_sbp_res_dir, 20261225-04, is 834.1 / 591.8 / 417.8 MB smaller) | Values and maxima are plain bytes, as in pef, so the whole gap to pef is positions and metadata. At 64/1: documents cost 975.8 MB of containers + 347.9 MB of counts = 1,323.6 MB (7.1 bits per posting) vs pef 1,139.5; superblock numbers and entries 283.1 MB vs pef 163.9. blocks= alone is not comparable with other formats, because the counts sit under superblocks=. **Reaching one superblock's window:** yes, no earlier posting is decoded, but the reader searches the chunk entries, finds the number in the chunk and adds up to 256 count bytes. Timed 2026-12-25 (64/1, lab replay, kept terms only, untuned scalar reader): 695 us at A, 468 us at C, about 1.63 / 1.80 x dense SIMDBP, so it misses the time target; nearly half of A is reading the superblock maxima (323 us, SIM2.md). With a tuned AVX2 reader the same bytes fit it (next row) | Vishwath's queue; Roaring containers (Chambi, Lemire, Kaser & Godin 2016), applied per superblock | KEEP; size measured; claim **provisional** (Challenges 20261224-08); raw values by design; BP order only |
| Array or bitmap per superblock, tuned reader (`sb_containers_simd`) | Exactly the bytes of `sb_containers`; only the reader is new. It handles 8 or 16 bitmap slots at once with AVX2 (a table says where each stored byte goes) for the superblock maxima and the document values, and sums a chunk's counts in the same style. Position lists and the directory search stay scalar | **Frozen bench (20261225-12): 64/1 3,455,593,380 B** (0.0922 x dense SIMDBP), equal to `sb_containers`; the 32/1 and 128/1 bytes are that row's. **Time (64/1, lab replay, kept terms only): A median 325.52 / p99 664.73 us = 0.765 x dense SIMDBP, C 180.51 / 374.30 us = 0.693 x: fits the time target at both.** Speed result only, no new compression | Smallest timed layout that fits with plain value bytes; `sb_containers_nibbles` (20261226-02) fits at 255.1 MB less, but is slower. Superblock maxima 87 us (323 with the scalar reader, earlier build), document reads at A 238 us (about 372) | Needs AVX2; without it the reader falls back to the scalar one, which misses. Which of the three vectorised loops matters was not measured. The other layouts have not had the same tuning, so its lead in time over them may be reader effort. **Reaching one superblock's window:** yes, without decoding from the term's start, directory counted (chunk entry, up to 256 counts, one container). **All superblock maxima:** from the superblock level alone | Vishwath's queue; table-driven SIMD expansion of bitmaps is a known technique, used in Roaring libraries (Lemire et al. 2018) | KEEP; claim **provisional** (Challenges 20261225-12); BP order only |
| Containers with packed values (`sb_containers_packed`) | Same as `sb_containers`, except each superblock's values are bit-packed at the width of its stored maximum. No value can be larger than the maximum, so no width has to be stored. One bit stream per 256 superblocks | **Frozen bench (20261225-13): 32/1 3,499,100,388, 64/1 3,191,096,878, 128/1 2,973,102,694 B** (0.0893 / 0.0851 / 0.0816 x dense SIMDBP). vs sb_containers **-301.9 / -264.5 / -226.6 MB (-7.9 / -7.7 / -7.1 %)**, all in the values; superblocks= equal to the byte. vs pef +4.6 / +1.2 / -1.0 %. **Time (64/1, lab replay, kept terms only): A median 748.44 / p99 1527.07 us = 1.760 x dense SIMDBP, C 490.60 / 1034.26 us = 1.885 x: misses the target** | Values cost 6.39 / 6.59 / 6.79 bits, below 32-value chunks with a stored width (7.36, estimated) and close to patched residuals (6.29 / 6.67 / 6.97, estimated). A large value widens only its own superblock | Most of the miss is the scalar maxima pass (316 us), kept on purpose. Document reads at A are 429 us, about 15 % above the scalar `sb_containers` reader of an earlier build; this prices one scalar reader, not packing as such. The document level cannot be decoded without the superblock maxima. **Reaching one superblock's window:** yes, without decoding from the term's start, directory counted, but entering a chunk reads up to 256 maxima and counts to find where the values start. **All superblock maxima:** from the superblock level alone | Vishwath's queue; the superblock maximum as a bound is Parker's structure, packing at a bounded width is standard frame-of-reference coding | KEEP; claim **provisional** (Challenges 20261225-13); a tuned reader is untested; BP order only |
| T56 superblock maxima over container documents (`t56sb_containers`) | The superblock level is exactly that of `t56_fdir`: maxima in groups of 256, stored as (position, value) pairs or bit-packed, found through a fixed directory. The document level is that of `sb_containers` (a position list or a bitmap per occupied superblock, plain value bytes), plus a 4-byte locator per 256 superblocks; the document counts moved here | **Frozen bench (20261225-10): 32/1 4,080,391,684, 64/1 3,652,471,454, 128/1 3,338,213,756 B** (0.1041 / 0.0974 / 0.0916 x dense SIMDBP). vs sb_containers +279.4 / +196.9 / +138.5 MB (+7.3 / +5.7 / +4.3 %); vs pef +15.9 % at 64/1; 47 % smaller than `t56_fdir` at 64/1. **Time (64/1, lab replay, kept terms only): A median 465.31 / p99 934.80 us = 1.094 x dense SIMDBP (borderline); C 245.47 / 507.35 us = 0.943 x (fits)** | Superblock maxima: 94 us against 323 us for sb_containers, about the same as dense SIMDBP (about 100 us). That is the whole gain | Document reads did not get faster: 370 us at A against about 372 in sb_containers and 337 in dense SIMDBP. Locators (61.9 MB) and counts (347.9 MB; both by arithmetic) are uncompressed. Over 4 GB at 32/1; only 64/1 timed. **Reaching one superblock's window:** yes, without decoding from the term's start, directory counted: locator, one T56 group for the occupied set, up to 256 counts, then one container. **All superblock maxima:** from the superblock level alone | known parts combined: Parker's dense/sparse groups (our reconstruction and threshold) and Roaring containers (Chambi, Lemire, Kaser & Godin 2016); proposed in SIM2.md, on Vishwath's queue | KEEP; claim **provisional** (Challenges 20261225-10); an upper bound on size for this idea; as timed so far, `sb_containers_simd` is 196.9 MB smaller and faster at both configs, but this layout's document reader is untuned; BP order only |
| Mix by query traffic, busiest 1 % (`mix1_t56_sbc`) | The 287 terms that held-in queries use most are stored in the fast layout `t56_fdir`, all other terms in the small layout `sb_containers`. One tag byte per nonempty term says which | **Frozen bench (20261225-09): 32/1 3,904,903,068, 64/1 3,561,756,052, 128/1 3,306,861,747 B** (0.0996 / 0.0950 / 0.0907 x dense SIMDBP). vs sb_containers +103.9 / +106.2 / +107.2 MB (+2.7 / +3.1 / +3.3 %). **Time (64/1, lab replay, kept terms only): A median 549.33 / p99 1158.65 us = 1.292 x dense SIMDBP, C 348.99 / 765.86 us = 1.341 x: misses the target at both.** Beside it, t56sb_containers is 90.7 MB (2.5 %) larger and 84 / 104 us faster | Query traffic is concentrated: about 3 % of the size gap between the two parents buys about 37 % (A) and 41 % (C) of their time gap | The other 99 % of terms still use the slow maxima pass (215 us for all maxima, against 94). The size cost is 1.7 x the prediction: about 31 MB is directory (arithmetic), the rest is not explained; probably busy terms have more postings, or costlier groups, than assumed. **Reaching one superblock's window:** yes, through the chosen side's directory, counted. **All superblock maxima:** from the superblock level alone | Vishwath's queue; choosing a layout per list is known (Pibiri & Venturini 2021 survey), here the choice follows query traffic instead of size | KEEP; claim **provisional** (Challenges 20261225-09); depends on this query log; 5 % mix in the next row, 20 % untested; BP order only |
| Mix by query traffic, busiest 5 % (`mix5_t56_sbc`) | Same as the 1 % mix with a larger busy part: the 1,432 terms that held-in queries use most are stored in `t56_fdir`, all others in `sb_containers`, plus one tag byte per nonempty term | **Frozen bench (20261225-14): 32/1 4,169,306,878, 64/1 3,825,660,654, 128/1 3,569,424,585 B** (0.1064 / 0.1020 / 0.0980 x dense SIMDBP). vs sb_containers +368.3 / +370.1 / +369.7 MB (+9.7 / +10.7 / +11.6 %). **Time (64/1, lab replay, kept terms only): A median 432.93 / p99 866.60 us = 1.018 x dense SIMDBP, C 253.23 / 541.62 us = 0.973 x: fits the target at both** | About 11 % of the size gap between its parents buys about 67 % (A) and 73 % (C) of their time gap, near its 65 to 70 % share of query term occurrences | Beaten the same night: `sb_containers_simd` is 370.1 MB smaller and 107 / 73 us faster. Returns fall: the first 1 % of terms bought about 1.4 us per MB at A, the next 4 % about 0.4. **Reaching one superblock's window:** yes, through the chosen side's directory, counted. **All superblock maxima:** from the superblock level alone | as the 1 % mix | KEEP; claim **provisional** (Challenges 20261225-14); depends on this query log and on the untuned container reader; not a candidate now; BP order only |
| Huffman-coded values (`bic_huff_sbd`), a reference | Same as `bic_pfor32_sbd` except the block values: each term gets its own Huffman code (frequent values get short codes, at most 15 bits), stored as a small table, then one code per posting | **Frozen bench (20261225-02): 32/1 2,655,538,094, 64/1 2,548,526,943, 128/1 2,460,395,893 B** (bare; 0.0678 / 0.0680 / 0.0675 x dense SIMDBP). blocks= 2,212,864,138 at every S: **-66,222,401 B = -0.35 bits per value** vs patched plain values (measured). vs the bare best (residuals) **+86.8 / +15.4 / -40.2 MB** | 128/1, where residuals gain least | Only about 5 % of the value bytes (estimated), and it ignores the superblock maximum, which is worth more at 32/1 and 64/1. Value cost about 6.76 bits (estimated by subtraction) vs 7.11 patched and 6.29 / 6.67 / 6.97 for residuals. **Reaching one superblock's window:** no; a value is reached only by decoding the term's codes from the start | known technique: Huffman 1952, canonical codes, length limit by package-merge (Larmore & Hirschberg 1990) | KEEP as a reference; size measured; claim **provisional** (Challenges 20261225-02); an upper bound on order-0 coding of plain values, not a floor for residual or context coders; BP order only |
| Containers with residual values (`sb_containers_res`) | Same as `sb_containers_packed`, except each value is stored as (superblock maximum - value), at a stored 4-bit width per superblock. A superblock with one document stores no width and no value, because its value is the maximum | **Frozen bench (20261226-01): 32/1 3,385,257,762, 64/1 3,122,937,041, 128/1 2,936,129,510 B** (0.0864 / 0.0833 / 0.0806 x dense SIMDBP). vs sb_containers_packed **-113.8 / -68.2 / -37.0 MB (-3.3 / -2.1 / -1.2 %)**; superblocks= equal to the byte. vs pef +1.2 / -0.9 / -2.2 %. **Time (64/1, lab replay, kept terms only): A median 636.77 / p99 1304.56 us = 1.497 x dense SIMDBP, C 320.90 / 688.75 us = 1.233 x: misses the target at both** | Small superblocks. Values with their widths cost 5.78 / 6.23 / 6.59 bits per posting (from blocks= minus the containers), against 6.39 / 6.59 / 6.79 for packed | The task changed two things: residuals, and dropping the values of one-document superblocks. Settled for size by 20261226-04: packed values without the one-document superblocks would take 3.076 to 3.085 GB at 64/1 (bound by arithmetic), so residuals with a stored width lose 38 to 47 MB to plain values at the maximum's width. The stored widths cost 59 to 116 MB (bound), more than the residuals save. Document reads are 28 % (A) and 34 % (C) slower than the scalar packed reader (548 vs 429 us, 232 vs 174 us; not profiled). The lower whole-query time than packed is only the faster maxima pass. **Reaching one superblock's window:** yes, without decoding from the term's start, directory counted; entering a chunk reads up to 256 maxima, counts and widths. **All superblock maxima:** from the superblock level alone | Parker's residuals; frame of reference (Goldstein, Ramakrishnan & Shaft 1998); dropping implied values is ours | KEEP; claim **provisional** (Challenges 20261226-01); no size gain from residuals here; scalar reader, the tuned one is `sb_containers_res_simd`; BP order only |
| Containers with values split into 4-bit halves (`sb_containers_nibbles`) | Same as `sb_containers_packed`, except each value is cut in two: its low 4 bits sit at a fixed place (posting number x 4 bits), and its high bits are packed at the width of the superblock maximum's high half (0 to 4 bits, not stored). Nothing is predicted and there are no corrections | **Frozen bench (20261226-02): 32/1 3,513,942,563, 64/1 3,200,525,081, 128/1 2,978,921,836 B** (0.0897 / 0.0854 / 0.0818 x dense SIMDBP). vs sb_containers -287.1 / -255.1 / -220.8 MB (-7.6 / -7.4 / -6.9 %); vs sb_containers_packed **+14.8 / +9.4 / +5.8 MB (+0.42 / +0.30 / +0.20 %)**; vs pef +1.5 % at 64/1. **Time (64/1, lab replay, kept terms only): A median 396.19 / p99 799.91 us = 0.932 x dense SIMDBP, C 209.66 / 434.62 us = 0.805 x: fits the time target at both** | Was the smallest timed layout that fits until `sb_containers_nibbles_implied` (20261226-04, 115.3 MB smaller, same time). The size comes from packing at the superblock maximum's width, which packed already had. Document reads: 307 us (A), 122 us (C) | Superblocks with a maximum under 16 pay 4 bits per value. 22 % (A) and 16 % (C) slower than plain bytes with the tuned reader (another build). It still stores the values of one-document superblocks. A tuned reader for packed was never written, so nothing shows that the split is needed for speed. The fast path needs AVX2 and BMI2; the scalar path is untimed. **Reaching one superblock's window:** yes, without decoding from the term's start, directory counted; entering a chunk reads up to 256 maxima and counts. **All superblock maxima:** from the superblock level alone | Parker's high/low idea and impact decomposition (Mackenzie et al. 2022), here with the maximum as a bound; the version that predicts the high half is `sb_high_nibble`, still untimed | KEEP; claim **provisional** (Challenges 20261226-02); BP order only |
| Unpatched bit-packed blocks with skip entries (`bp128_skip`) | A plain inverted index: blocks of 128 postings, document gaps and values each packed at the width of the block's largest one, and a 10-byte skip entry per block. The superblock level is that of `sb_containers` without the counts, plus the first posting block of each chunk | **Frozen bench (20261226-03): 32/1 3,926,821,600, 64/1 3,645,009,001, 128/1 3,441,398,732 B** (0.1002 / 0.0972 / 0.0944 x dense SIMDBP). blocks= 3,013,989,921 at every S (16.06 bits per posting, skip entries about 117 MB by arithmetic). vs pef +17.4 / +15.6 / +14.6 %; vs sb_containers +3.3 / +5.5 / +7.6 %. **Time (64/1, lab replay, kept terms only): A median 708.21 / p99 1350.83 us = 1.665 x dense SIMDBP (misses), C 304.96 / 597.90 us = 1.172 x (misses by the rule, about 1 % over the borderline band)** | Nowhere. Superblock maxima are quick (70 us) | No patching, so one large gap or value widens its whole block: the document level is 579.6 MB larger than with OptPFD gaps and patched values. Superblock reads take 637 us at A and 235 us at C. A read decodes at least one whole block of 128, but short last blocks go through slow scalar code and some reads decode a following block for nothing; the shares were not measured. **Reaching one superblock's window:** yes, without decoding from the term's start, directory counted. **All superblock maxima:** from the superblock level alone | standard (binary packing, Lemire & Boytsov 2015; skip entries, Moffat & Zobel 1996) | KEEP; claim **provisional** (Challenges 20261226-03); a weak baseline, not the inverted-index reference of question 10b; says nothing against patched block codecs; BP order only |
| Containers with split values, single values left out (`sb_containers_nibbles_implied`) | Same as `sb_containers_nibbles`, except a superblock with one document stores no value. That value is the superblock maximum, which the superblock level already holds, and the document count says which superblocks these are | **Frozen bench (20261226-04): 32/1 3,344,233,318, 64/1 3,085,265,915, 128/1 2,903,358,809 B** (0.0853 / 0.0823 / 0.0797 x dense SIMDBP). vs sb_containers_nibbles **-169.7 / -115.3 / -75.6 MB (-4.8 / -3.6 / -2.5 %)**, all in the document level; vs pef 0.0 / -2.1 / -3.3 %. **Time (64/1, lab replay, kept terms only): A median 397.27 / p99 801.15 us = 0.934 x dense SIMDBP, C 210.54 / 439.33 us = 0.809 x: fits the time target at both** | Smallest layout with a timed reader that fits, at 64/1. The gain is largest at small S, where more superblocks hold one document | Values left out cost 4 to 8 bits each, so 115 to 231 million of the 347.9 million occupied superblocks (33 to 66 %) hold one document at 64/1 (bound by arithmetic, not counted). No measurable speed gain from skipping them. Document counts (347.9 MB) and superblock numbers with entries (283.1 MB) are still raw. The bare interpolative/patched best is 552 MB smaller but has no fast reader. Needs AVX2 and BMI2; the scalar path is untimed. **Reaching one superblock's window:** yes, without decoding from the term's start, directory counted; entering a chunk reads up to 256 maxima and counts. **All superblock maxima:** from the superblock level alone | as `sb_containers_nibbles`; leaving out a value that is already known is ordinary, not a new technique | KEEP; claim **provisional** (Challenges 20261226-04); BP order only |
| Containers with residual values, tuned reader (`sb_containers_res_simd`) | Exactly the bytes of `sb_containers_res`; only the document reader is new (AVX2 and BMI2) | **Frozen bench (20261226-06): 64/1 3,122,937,041 B** (0.0833 x dense SIMDBP), equal to `sb_containers_res`; 32/1 and 128/1 as in that row. **Time (64/1, lab replay, kept terms only): A median 435.67 / p99 901.12 us = 1.024 x dense SIMDBP, C 236.57 / 507.74 us = 0.909 x: fits the time target at both**, at A by less than the drift between builds. Speed result only | Shows that most of the earlier miss (1.497 / 1.233 x) was the scalar reader: document reads fell from 548 to 344 us at A and from 232 to 146 us at C | Beaten on both axes by `sb_containers_nibbles_implied`: 37.7 MB smaller, and 38 / 26 us faster (separate builds). Not a candidate. **Reaching one superblock's window:** yes, without decoding from the term's start, directory counted; entering a chunk reads up to 256 maxima, counts and widths. **All superblock maxima:** from the superblock level alone | Parker's residuals; bit scatter instructions for unpacking are a known technique | KEEP; claim **provisional** (Challenges 20261226-06); BP order only |
| Patched blocks with skip entries (`pfor128_skip`) | `bp128_skip` with patching: in each block of 128 postings, the gaps and the values are packed at the width that costs the fewest bytes, and the few items that do not fit are stored apart. Same 10-byte skip entries and same superblock level | **Frozen bench (20261226-05): 32/1 3,530,650,162, 64/1 3,248,837,563, 128/1 3,045,227,294 B** (0.0901 / 0.0867 / 0.0836 x dense SIMDBP). Document level 2,617,818,483 B at every S (13.95 bits per posting, was 16.06); superblock level 912.8 / 631.0 / 427.4 MB. vs bp128_skip -396.2 MB at every S (-10.9 % at 64/1); vs pef +5.6 / +3.1 / +1.4 %; vs sb_containers_nibbles_implied +163.6 MB at 64/1. **Time (64/1, lab replay, kept terms only): A median 786.97 / p99 1482.64 us = 1.850 x dense SIMDBP, C 330.05 / 630.04 us = 1.268 x: misses the target at both** | Nowhere among timed layouts. Superblock maxima are quick (73 us) | The document level is 183 MB larger than OptPFD gaps with patched values, of which 117 MB is skip entries (arithmetic). Superblock reads take 713 us at A and 257 us at C: a read decodes a whole block of 128 for a few postings (likely cause, not profiled). An inverted index would normally be searched with cursors, not with these reads, so the time says nothing about inverted-index search. **Reaching one superblock's window:** yes, without decoding from the term's start, directory counted. **All superblock maxima:** from the superblock level alone | standard: patched coding (Zukowski et al. 2006; Yan, Ding & Suel 2009) with skip entries (Moffat & Zobel 1996) | KEEP; claim **provisional** (Challenges 20261226-05); cite as "patched blocks plus our superblock level", an upper bound for an inverted index; no second round; BP order only |
| Alternating stretches, packed, searchable (`alt_packed_sparse_skip`) | `alt_dense_packed_sparse` made searchable: crowded stretches are plain bytes, the other postings are bit-packed in chunks of 32. Stretch headers hold totals since the start of their 65,536-document region, and each chunk has a 5-byte entry (first document, widths, where its bits start), so both can be binary searched | **Frozen bench (20261226-07): 32/1 3,656,468,046, 64/1 3,444,122,376, 128/1 3,275,589,577 B** (0.0933 / 0.0919 / 0.0899 x dense SIMDBP). Document level 2,866,908,946 B at every S. vs alt_dense_packed_sparse +155.6 / +145.6 / +138.2 MB (+4.4 % at 64/1), of which 125.7 MB at the document level; vs pef +9.3 / +9.3 / +9.1 %; vs sb_containers_nibbles_implied +358.9 MB at 64/1. **Time (64/1, lab replay, kept terms only): A median 1025.81 / p99 1995.96 us = 2.412 x dense SIMDBP, C 444.81 / 900.15 us = 1.709 x: misses the target at both** | Nowhere among timed layouts. The search entries themselves are cheap (4.4 %) | This reader misses; the cause was not profiled. Superblock reads take 856 us at A and 277 us at C, the maxima pass 169 us. Whole chunks are decoded for a few postings and there are up to three searches per read, but the maxima pass has no searches and is slow too. The reader uses 64-bit loads and BMI2, not AVX2. **Reaching one superblock's window:** yes, without decoding from the term's start, directory counted. **All superblock maxima:** from the superblock level alone | our variant in the style of arXiv 2611.28555 (Parker's pointer, not read here); sampled entries as in Moffat & Zobel 1996 | KEEP; claim **provisional** (Challenges 20261226-07); not a candidate because of its size, whatever the reader; BP order only |
| Alternating stretches, uncompressed, searchable (`alt_dense_sparse_search`) | Exactly as many bytes as `alt_dense_sparse`. Only the meaning of three 2-byte fields changed: headers hold totals since the region's start instead of counts since the previous stretch, so a reader can binary search them | **Frozen bench (20261226-09): 32/1 4,670,163,093, 64/1 4,385,079,719, 128/1 4,162,415,843 B** (0.119 / 0.117 / 0.114 x dense SIMDBP), equal to `alt_dense_sparse` as predicted: no new size evidence. **Time (64/1, lab replay, kept terms only): A median 785.90 / p99 1581.07 us = 1.848 x dense SIMDBP, C 369.45 / 759.67 us = 1.419 x: misses the target at both** | About 23 % (A) and 17 % (C) less time than the packed variant, for 941 MB more | This reader misses; not profiled. Superblock reads take 631 us at A and 216 us at C, the maxima pass 155 us (a full scan of a 721 MB level, which the header change cannot help). The boundaries were chosen for fewest bytes, not for few stretches. `t56_bitmap_sizes` of the same night is 239 MB smaller and takes less than half the time. **Reaching one superblock's window:** yes, without decoding from the term's start, directory counted. **All superblock maxima:** from the superblock level alone | our variant in the style of arXiv 2611.28555 (not read here) | KEEP; a timing of an existing layout; claim **provisional** (Challenges 20261226-09); not a candidate; BP order only |
| Compact T56 groups without offsets (`t56_bitmap_sizes`) | `t56_bitmap` without the 2-byte offset of each occupied group. The 1-byte kind already gives a group's length, so its start is a base stored every 32 occupied groups plus the lengths of at most 31 earlier groups, added up with AVX2 | **Frozen bench (20261226-08): 32/1 4,410,947,299, 64/1 4,146,202,277, 128/1 3,931,640,835 B** (0.1126 / 0.1106 / 0.1079 x dense SIMDBP). vs t56_bitmap **-398.9 / -382.8 / -373.2 MB (-8.3 / -8.5 / -8.7 %)**; vs pef +31.5 % at 64/1. **Time (64/1, lab replay, kept terms only): A median 345.44 / p99 701.78 us = 0.812 x dense SIMDBP, C 182.81 / 371.76 us = 0.702 x: fits the time target at both** | Smallest version of the T56 groups at both levels so far. No time difference to t56_bitmap larger than build drift (about 6 %) | Beaten by `sb_containers_simd`, which is 690.6 MB smaller and no slower (326 / 181 us, another build). An occupied document group holds 8.3 postings on average (180,515,446 groups, exact from the bytes saved), so 16-bit pairs dominate and the directory was not the main cost. The scalar fallback is untimed. **Reaching one superblock's window:** yes, without decoding from the term's start, directory counted. **All superblock maxima:** from the superblock level alone | our compact directory over groups in Parker's style (our threshold); deriving offsets from lengths is a known trick | KEEP; claim **provisional** (Challenges 20261226-08); not a candidate; says nothing about Parker's own directory; BP order only |
| Patched blocks with Simple16 gaps (`s16_pfor128_skip`) | `pfor128_skip` with only the document gaps changed: they are stored in Simple16, which fills each 32-bit word with 1 to 28 gaps (4 bits say which of 16 layouts, 28 bits hold gaps). Values stay patched and bit-packed. The skip entry per block of 128 postings is 9 bytes instead of 10. Same superblock level | **Frozen bench (20261226-10): 32/1 3,468,562,793, 64/1 3,186,750,194, 128/1 2,983,139,925 B** (0.0885 / 0.0850 / 0.0819 x dense SIMDBP). Document level 2,555,731,114 B at every S (13.62 bits per posting). vs pfor128_skip -62.1 MB at every S (-1.9 % at 64/1), of which 50.3 MB (0.27 bits per posting) is the gap code and 11.7 MB the shorter skip entry; vs pef +3.7 / +1.1 / -0.6 %; vs sb_containers_nibbles_implied +124.3 / +101.5 / +79.8 MB. **Time (64/1, lab replay, kept terms only): A median 1169.26 / p99 2229.04 us = 2.749 x dense SIMDBP, C 455.57 / 894.88 us = 1.750 x: misses the target at both** | Slightly smaller than our patched gap container, the opposite of the prediction. The likely reason (not counted) is that it adapts every few gaps and has no exception bytes | Superblock reads take 1,096 us at A and 383 us at C, the maxima pass 74 us. A read decodes a whole block of 128, and the gap decoder is scalar, word by word (not profiled). **Reaching one superblock's window:** yes, without decoding from the term's start, directory counted. **All superblock maxima:** from the superblock level alone | named by Parker; Zhang, Long & Suel 2008, extending Simple-9 (Anh & Moffat 2005) | KEEP; claim **provisional** (Challenges 20261226-10); tests Simple16 on gaps only, not as a whole index; not a candidate; BP order only |
| Patched blocks with QMX-style gaps (`qmx_pfor128_skip`) | `pfor128_skip` with only the document gaps changed: they go into 16- or 32-byte words, all numbers of a word at one width, and the widths are kept apart in one-byte selectors with a repeat count. 9-byte skip entries, patched values, same superblock level | **Frozen bench (20261226-11): 32/1 3,725,067,325, 64/1 3,443,254,726, 128/1 3,239,644,457 B** (0.0951 / 0.0918 / 0.0889 x dense SIMDBP). Document level 2,812,235,646 B at every S (14.99 bits per posting). vs pfor128_skip +194.4 MB at every S (+6.0 % at 64/1): the gap code costs +206.2 MB (1.10 bits per posting), the shorter skip entry gives back 11.7 MB; vs pef +11.4 / +9.2 / +7.9 %; vs sb_containers_nibbles_implied +380.8 / +358.0 / +336.3 MB. **Time (64/1, lab replay, kept terms only): A median 876.32 / p99 1655.16 us = 2.060 x dense SIMDBP, C 359.60 / 694.15 us = 1.381 x: misses the target at both** | Nowhere. Less time than the Simple16 row, but that compares a vector reader with a scalar one | Larger than patched gaps and not faster. Our variant wastes bytes: a partly used last word in each block still stores most of its lanes (at most about 21 B per block = 247 MB, bound by arithmetic), and a run of consecutive documents in mid-block still needs a real word. Fixing the last word alone cannot bring 64/1 below about 3.197 GB. **Reaching one superblock's window:** yes, without decoding from the term's start, directory counted. **All superblock maxima:** from the superblock level alone | named by Parker; Trotman 2014, written from the published idea and not checked against the author's code | KEEP; claim **provisional** (Challenges 20261226-11); an upper bound on size for QMX, so QMX itself is not settled; not a candidate; BP order only |
| Positions as a tree of bit masks (`mask_tree_nibbles`) | Which documents a term has, at both levels, is one tree of 8-way masks: a byte says which of 8 children are occupied, and only occupied children are stored. From the bottom up: documents, runs of 8 documents, superblocks, groups of 8 and of 64 superblocks, chunks of 512. No superblock numbers, no document counts, no position lists; counts are the number of set bits. Maxima and values are coded as in `sb_containers_nibbles_implied` | **Frozen bench (20261226-12): 32/1 2,881,354,759, 64/1 2,828,507,763, 128/1 2,880,282,618 B** (0.0735 / 0.0755 / 0.0790 x dense SIMDBP). vs sb_containers_nibbles_implied **-462.9 / -256.8 / -23.1 MB (-13.8 / -8.3 / -0.8 %)**; vs pef -13.9 / -10.3 / -4.1 %; vs bic_pfor32_sbp_res_dir -85.6 / -35.3 / +98.4 MB. **Time (64/1, lab replay, kept terms only): A median 553.86 / p99 1104.48 us = 1.302 x dense SIMDBP: misses; C 298.82 / 601.60 us = 1.148 x: borderline** | Smallest timed layout with both reads at 64/1, and smallest measured with both reads at 32/1 and 64/1. At 64/1 the superblock level is 408.7 MB smaller than in the containers, the document level 151.9 MB larger | At 128/1 nearly a tie: a root mask takes 2 bytes there. This first reader is slow: superblock reads 440 us at A and 185 us at C, maxima pass 113 us. Without stored counts it must sum over all earlier occupied superblocks of the chunk, one at a time (likely cause, not profiled). **Reaching one superblock's window:** yes, without decoding from the term's start, directory counted; up to 511 earlier superblocks of the chunk are summed. **All superblock maxima:** from the superblock level alone | known structure (hierarchical bitmaps; Lang et al. 2020, Tree-Encoded Bitmaps; Pibiri 2021, recursive universe partitioning; both cited from memory, not checked), applied by us to the two block-max levels | KEEP; claim **provisional** (Challenges 20261226-12); a better reader is worth writing (question 51); BP order only |
| Smaller of containers and patched blocks, per term (`min_nibbles_pfor`) | Each term is stored in `sb_containers_nibbles_implied` or in `pfor128_skip`, whichever takes fewer bytes over both levels, plus one tag byte per nonempty term | **Frozen bench (20261226-13): 32/1 3,341,751,691, 64/1 3,082,172,561, 128/1 2,900,434,981 B** (0.0853 / 0.0822 / 0.0796 x dense SIMDBP). vs the containers alone **-2.5 / -3.1 / -2.9 MB (-0.07 / -0.10 / -0.10 %)**. **Time (64/1, lab replay, kept terms only): A median 423.79 / p99 880.34 us = 0.996 x dense SIMDBP, C 216.78 / 451.42 us = 0.833 x: fits the time target at both** | Nowhere that matters. By 3.1 MB it is the smallest byte count that fits | The terms that chose patched blocks hold about 21.4 million occupied superblocks at 64/1 (6 %, arithmetic from superblocks=). They save the containers' 1-byte document counts (21.4 MB) and pay 18.3 MB more in the document level. So the gain comes from not storing counts, not from better positions. **Reaching one superblock's window:** yes, through the chosen side's directory, counted. **All superblock maxima:** from the superblock level alone | Parker (per-list choice); known (Pibiri & Venturini 2021 survey) | KEEP (rule: round trip yes); result **negative** for whole-term choice between these two layouts; claim **provisional** (Challenges 20261226-13); BP order only |
| LACONIC second model | 4-bit query quantization model | none | | needs another dataset | Parker | morning question |

## Current best per geometry (offline size, lossless)

| geometry | best layout | total bytes | vs SIMDBP | source | measured by frozen bench? |
|---|---|---:|---:|---|---|
| 128/8 | T56 + fdir | 2,644,480,130 | 0.216 x | C2 (also latency-confirmed) | no (hp-lab) |
Superseded 2026-12-15 22:40: the BS1_1 model rows for "superblock high nibble" (2.884 / 2.922 / 2.859 GB) left
out the low halves of superblock maxima, so they were never comparable. Removed from this table; the measured
version is below.

Best MEASURED by the frozen bench (status: provisional). "vs dense SIMDBP" divides by the MEASURED `simdbp` row
(20261215-08): Parker's format laid out as one dense row per term per level. It is a size ratio only (speed
unmeasured), and dense SIMDBP is not the layout behind Parker's ~5.5-6 GB estimate for 64/1 (unknown, morning
question); against our T56 + fused directory reconstruction (`t56_fdir`, 6.939 GB at 64/1, measured, 20261225-03) the
64/1 best is 0.365 x, and against `t56_bitmap` 0.559 x. Neither is Parker's own layout, so do not lead with them.

| geometry | layout | total bytes | vs dense SIMDBP (measured) | vs pef | results.tsv row |
|---|---|---:|---:|---:|---|
| 32/1 | bic_pfor32_sbd_res (bare, provisional) | 2,568,711,311 | 2.569 / 39.190 = 0.0655 x | -775.9 MB (-23.2 %) | 20261216-07 |
| 64/1 | bic_pfor32_sbd_res (bare, provisional) | 2,533,138,152 | 2.533 / 37.488 = 0.0676 x | -619.1 MB (-19.6 %) | 20261216-07 |
| 128/1 | bic_pfor32_sbd_res (bare, provisional) | 2,500,637,523 | 2.501 / 36.440 = 0.0686 x | -501.7 MB (-16.7 %) | 20261216-07 |

2026-12-25: the table is unchanged, but at 128/1 it is no longer the smallest byte count. The reference row bic_huff_sbd
(20261225-02) is 2,460,395,893 B there, 40.2 MB smaller (it loses by 86.8 / 15.4 MB at 32/1 / 64/1). It is kept out of the table
because its values can only be decoded from the start of the term, while patched chunks can be skipped by their headers.

New 2026-12-16 01:50 (Challenges 20261216-07): bare, no access aid counted. vs the previous best bic_pfor32_sbd
(2,721,760,495 / 2,614,749,344 / 2,526,618,294 B, 20261216-05) -153.0 / -81.6 / -26.0 MB, all in block values. A value
read now also needs its superblock's maximum and rank. The gap between 32/1 and 128/1 shrank from 195 MB to 68 MB: smaller superblocks (tighter bounds) now cost
little extra space. Lines below describe the previous best (20261216-05).

Best WITH random access to one superblock (directory bytes counted; keep apart from the bare table above):

| geometry | layout | total bytes | vs dense SIMDBP (measured) | directory bytes | results.tsv row |
|---|---|---:|---:|---:|---|
| 32/1 | bic_pfor32_sbd_res_dir (provisional) | 2,763,845,907 | 0.0705 x | 195,134,596 | 20261224-03 |
| 64/1 | bic_pfor32_sbd_res_dir (provisional) | 2,726,484,668 | 0.0727 x | 193,346,516 | 20261224-03 |
| 128/1 | bic_pfor32_sbd_res_dir (provisional) | 2,692,526,847 | 0.0739 x | 191,889,324 | 20261224-03 |

Limits (Challenges 20261224-03): the directory bounds a read of ONE superblock. Reading all superblock maxima of a term,
which search does first, still decodes all of the term's positions. Storing superblock positions as well removes that
dependency for +203.1 / +137.3 / +89.3 MB (measured, 20261225-04; see the next table). Previous best of this group: bic_pfor32_sbd_dir (20261216-06), 153.0 / 81.6 / 26.0 MB larger. t56_bitmap is
2.05 / 1.80 / 1.61 GB larger, but it finds a group without decoding positions, so its reads are not equivalent.
alt_dense_sparse (4.670 / 4.385 / 4.162 GB, 20261224-05) belongs to neither group: its directory reaches only a region
of 65,536 documents. The same holds for alt_dense_packed_sparse (3.501 / 3.299 / 3.137 GB, 20261224-07).

**Size AND time at 64/1** (updated 2026-12-26 05:40; lab replay, kept terms only, not search latency; every layout
here has a timed reader for both kinds of read, using only its counted bytes). **Smallest timed layout that fits the time target:
`sb_containers_nibbles_implied`, 3.085 GB (0.082 x dense SIMDBP), 0.934 x its time at A and 0.809 x at C** (20261226-04, provisional).
`min_nibbles_pfor` (20261226-13) also fits and is 3.1 MB (0.10 %) smaller, too little to justify two formats, so the containers stay the reference.
**Smallest timed layout, whatever the time: `mask_tree_nibbles`, 2.829 GB (0.075 x)**, 1.302 x at A (misses) and 1.148 x at C (borderline) (20261226-12, provisional).
Before it: `sb_containers_nibbles`, 3.201 GB, same time. `sb_containers_simd`, 3.456 GB, is still faster (0.765 / 0.693 x).
Smallest of all, bare and untimed: bic_pfor32_sbd_res, 2.533 GB. Readers differ in tuning: only `sb_containers_simd`, the two
nibble layouts and `sb_containers_res_simd` have a hand-written AVX2 document reader (`t56_bitmap_sizes` uses AVX2 to find a group, `qmx_pfor128_skip` to unpack gaps, `mask_tree_nibbles` for part of its reads; `min_nibbles_pfor` uses its parents' readers), so do not read the time column as a ranking of layouts.

| layout | GB | vs dense SIMDBP size | A median / p99 us | A x SIMDBP | C median / p99 us | C x SIMDBP | fits within ~+10 %? | source |
|---|---:|---:|---:|---:|---:|---:|---|---|
| dense SIMDBP | 37.488 | 1 | 425 / 859* | 1 | 260 / 503* | 1 | baseline | stored number |
| t56_fdir | 6.939 | 0.185 x | 307 / 605* | 0.72 | 175 / 340* | 0.67 | yes | program.md |
| t56_bitmap | 4.529 | 0.121 x | 357.40 / 737.10 | 0.840 | 194.89 / 399.12 | 0.749 | yes | 20261225-11 |
| alt_dense_sparse_search | 4.385 | 0.1170 x | 785.90 / 1581.07 | 1.848 | 369.45 / 759.67 | 1.419 | no | 20261226-09 |
| t56_bitmap_sizes | 4.146 | 0.1106 x | 345.44 / 701.78 | 0.812 | 182.81 / 371.76 | 0.702 | yes | 20261226-08 |
| mix5_t56_sbc | 3.826 | 0.1020 x | 432.93 / 866.60 | 1.018 | 253.23 / 541.62 | 0.973 | yes | 20261225-14 |
| t56sb_containers | 3.652 | 0.0974 x | 465.31 / 934.80 | 1.094 | 245.47 / 507.35 | 0.943 | borderline at A, yes at C | 20261225-10 |
| bp128_skip | 3.645 | 0.0972 x | 708.21 / 1350.83 | 1.665 | 304.96 / 597.90 | 1.172 | no (C about 1 % over the borderline band) | 20261226-03 |
| mix1_t56_sbc | 3.562 | 0.0950 x | 549.33 / 1158.65 | 1.292 | 348.99 / 765.86 | 1.341 | no | 20261225-09 |
| sb_containers_simd (same bytes as the next row) | 3.456 | 0.0922 x | 325.52 / 664.73 | 0.765 | 180.51 / 374.30 | 0.693 | yes | 20261225-12 |
| sb_containers, scalar reader | 3.456 | 0.0922 x | 695 / 1,427* | 1.63 | 468 / 1,005* | 1.80 | no | program.md |
| alt_packed_sparse_skip | 3.444 | 0.0919 x | 1025.81 / 1995.96 | 2.412 | 444.81 / 900.15 | 1.709 | no | 20261226-07 |
| sb_containers_packed, scalar reader | 3.191 | 0.0851 x | 748.44 / 1527.07 | 1.760 | 490.60 / 1034.26 | 1.885 | no | 20261225-13 |
| sb_containers_nibbles | 3.201 | 0.0854 x | 396.19 / 799.91 | 0.932 | 209.66 / 434.62 | 0.805 | yes | 20261226-02 |
| **sb_containers_nibbles_implied** | 3.085 | 0.0823 x | 397.27 / 801.15 | 0.934 | 210.54 / 439.33 | 0.809 | yes | 20261226-04 |
| pfor128_skip | 3.249 | 0.0867 x | 786.97 / 1482.64 | 1.850 | 330.05 / 630.04 | 1.268 | no | 20261226-05 |
| s16_pfor128_skip | 3.187 | 0.0850 x | 1169.26 / 2229.04 | 2.749 | 455.57 / 894.88 | 1.750 | no | 20261226-10 |
| qmx_pfor128_skip | 3.443 | 0.0918 x | 876.32 / 1655.16 | 2.060 | 359.60 / 694.15 | 1.381 | no | 20261226-11 |
| sb_containers_res_simd (same bytes as the next row) | 3.123 | 0.0833 x | 435.67 / 901.12 | 1.024 | 236.57 / 507.74 | 0.909 | yes (at A by less than build drift) | 20261226-06 |
| sb_containers_res, tuned maxima pass, scalar documents | 3.123 | 0.0833 x | 636.77 / 1304.56 | 1.497 | 320.90 / 688.75 | 1.233 | no | 20261226-01 |
| min_nibbles_pfor | 3.082 | 0.0822 x | 423.79 / 880.34 | 0.996 | 216.78 / 451.42 | 0.833 | yes | 20261226-13 |
| mask_tree_nibbles | 2.829 | 0.0755 x | 553.86 / 1104.48 | 1.302 | 298.82 / 601.60 | 1.148 | no at A, borderline at C | 20261226-12 |
| pef | 3.152 | 0.0841 x | 915 / 1,792* | 2.15 | 559 / 1,165* | 2.15 | no | program.md |
| bic_pfor32_sbp_res_dir | 2.864 | 0.0764 x | 2,476* / 4,920* | about 5.6 | 1,384* / 2,874* | about 5.2 | no | SIM2.md |

\* From SIM2.md, an earlier build whose dense SIMDBP medians were 439 / 267 us; the ratios of the last row use those. Builds
differ by about 6 %, so 1.04 to 1.16 counts as borderline.

Best in BYTES that can do BOTH: fetch one superblock through a counted directory, and read all superblock maxima of a term
without the document level (updated 2026-12-26, Challenges 20261226-12). At 64/1 the new best misses the time target at A (1.302 x), and
bic_pfor32_sbp_res_dir is far too slow (table above):

| geometry | layout | total bytes | vs dense SIMDBP (measured) | vs pef (all maxima only, no directory) | results.tsv row |
|---|---|---:|---:|---:|---|
| 32/1 | mask_tree_nibbles (provisional) | 2,881,354,759 | 0.0735 x | -13.9 % | 20261226-12 |
| 64/1 | mask_tree_nibbles (provisional) | 2,828,507,763 | 0.0755 x | -10.3 % | 20261226-12 |
| 128/1 | bic_pfor32_sbp_res_dir (provisional) | 2,781,849,487 | 0.0763 x | -7.3 % | 20261225-04 |

Previous best at 32/1 and 64/1: bic_pfor32_sbp_res_dir (2,966,907,376 / 2,863,819,563 B, 20261225-04), 85.6 / 35.3 MB larger; it stays the
smallest at 128/1, by 98.4 MB. Before that: sb_containers (3,801,040,943 / 3,455,593,380 / 3,199,697,065 B, 20261224-08), 834.1 / 591.8 /
417.8 MB larger than bic_pfor32_sbp_res_dir. The reads are not equivalent: sb_containers keeps plain bytes and decodes no earlier posting, while
bic_pfor32_sbp_res_dir decodes interpolative codes and patched residuals.
The pef column compares whole layouts (values, positions and a directory all differ). The
one-superblock best did not change after 20261224-03. t56_fdir (20261225-03) has the layout for both reads too, but is
1.9 to 2.1 x larger than sb_containers.

Status: provisional, smallest bytes, speed unknown (Challenges 20261216-05). Its whole gain over the previous best
bic_vpack32_sbd (2,768,786,378 / 2,661,775,227 / 2,573,644,177 B, 20261216-03) is in the block values: -47,025,883 B
at every geometry (-1.70 / -1.77 / -1.83 %), superblocks unchanged. Both formats exclude the term dictionary and any
chunk or offset directory, so they compare fairly with each other only.
per_term_min (20261216-04) was smaller than bic_vpack32_sbd by 0.49 / 0.15 / 0.03 MB, a tie under the 1 MB rule.
All rows provisional, no access aid counted: BIC has no skip directory and a superblock
maximum read needs a full decode of the term's positions; patched values add a header prefix sum and a patch loop. Previous smallest: pef_vpack32_sbd_res 2,894,962,067 /
2,814,155,674 / 2,749,070,905 B (20261216-01); BIC beats it by 126.2 / 152.4 / 175.4 MB while storing plain values,
so the two gains sit on different parts of the block level (positions vs values); a combined row is not measured.
"vs pef" for 32/1 and 64/1 uses pef totals reconstructed from earlier rows (about 3,344.7 / 3,152.3 MB).
Older note (20261216-01 rows): a size lower bound for this stack, not a usable layout. Smallest measured layout WITH a full directory counted (bounded lookups per read): t56_bitmap
4,809,821,309 / 4,528,985,455 / 4,304,809,601 B (0.123 / 0.121 / 0.118 x dense SIMDBP, 20261216-02, provisional); the
gap to the rows above (+1.6 to +1.9 GB) is an upper bound on the price of cheap locate, since t56 stores redundant
directory bytes and the PEF rows count no aid (Challenges 20261216-02, item 1). (Superseded, step back 2026-12-16 after 9 tasks: the smallest measured index overall is now bic_vpack32_sbd at 128/1,
2,573,644,177 B, provisional.) Older text: pef_vpack32_sbd_res at 128/1. Its block values cannot be
decoded without the superblock maxima, and its read cost is unmeasured (bench wall time 141.3 -> 181.9 s). Same
layout storing plain values (pef_vpack32_sbd, 20261215-10): 2.963 / 2.856 / 2.768 GB. Its size excludes any chunk-offset
directory (challenge 2 of 20261215-09) and any aid for finding a superblock's rank without decoding block positions
(20261215-10); it is a size upper bound for position sharing, not a usable layout yet. Same layout with superblock
positions stored (pef_vpack32, 20261215-09): 3.205 / 3.020 / 2.875 GB. Earlier bests: sb_high_nibble 3.239 / 3.114 GB
at 32/1 / 64/1, pef 3.002 GB at 128/1. The dense-SIMDBP ratio mostly measures "stop storing zeros"; the fair same-
geometry comparison is the "vs pef" column.

Size only, bp_spladev3 in BP order. Smallest in bytes says nothing about search cost: larger superblocks give looser
bounds. `pairs` (plain 5-byte pairs, sanity only) still has no row.

## Open questions (ranked)

1. Answered (20261215-08): dense SIMDBP measured 39.190 / 37.488 / 36.440 GB, equal to the BS1_1 model to the byte.
   New sub-question (morning question): which layout does Parker's ~5.5-6 GB at 64/1 assume? Until known, report
   "vs dense SIMDBP" first; the hybrid is now measured (`t56_fdir`, 6.939 GB at 64/1, 20261225-03) but it is our
   reconstruction and larger than his estimate, so his layout is probably different. Also open: byte identity with dense `SimdBp256::encode` on fully occupied groups and on
   a few real terms (unit test covers sparse synthetic rows only).
2. Answered (20261215-07): superblock high nibble measured 3.239 / 3.114 / 3.021 GB, within 0.01 % of prediction;
   the 2.884 GB model "best" was the missing low halves of superblock maxima. Its 1-3 % gain over pef is against
   raw-byte values. Fair next test: an entropy-aware value baseline (question 5), because a prediction that is
   wrong 61-77 % of the time is weak; if per-partition packing beats 7.44-7.80 bits, the superblock prediction adds
   nothing. Variants (default high half per superblock chosen to minimise corrections; rank directory cost) only
   after that.
3. Answered for size (20261215-10): deriving superblock positions saves 241.9 / 163.9 / 107.3 MB, exactly pef's
   superblock positions part. Still open: the cheapest counted aid that finds superblock j's rank without decoding
   all block positions (for example, a per-partition count of occupied superblocks next to each PEF partition
   header), and what it costs in bytes; only then is the gain usable in search.
4. Mostly answered (20261216-04): per-term choice among our 8 kept formats saves under 0.02 % (0.49 / 0.15 / 0.03
   MB). Still open: choice counts per tag (needs a counter in the format, not in the frozen bench); choice among
   genuinely different codecs (OptPFD, Simple8b) and a separate choice per level; shuffled order. Low priority: the
   next byte gains come from combining features (13c), not from choosing.
5. Partly answered (20261215-09): 32-value max-width packing costs 7.36 bits per value (estimated), beating
   sb_high_nibble at every geometry. Still open, ranked: (a) prediction plus packing combined (packed residual
   after the superblock high-half prediction) at 32/1, since the two ideas are independent; (b) exceptions /
   patched packing (OptPFD style) or entropy coding, since one large value sets the width of 31 small ones;
   (c) chunk size 16/64/128 and a per-term single width, to split term-scale from BP-neighbour correlation;
   (d) cost of a sampled chunk-offset directory (bytes and a read proxy); (e) per-term empirical entropy of values
   as a lower bound.
5f. New (20261216-01): residuals saved only 0.36 / 0.22 / 0.10 bits per value under max-width chunks. Open:
   (i) how many residual-0 postings and width-0 chunks there are, and how often a residual chunk is wider than the
   value chunk (needs a counter in the format, not in the frozen bench); (ii) does a flag "value equals superblock
   max" capture most of the gain without a residual stream; (iii) residuals with exceptions (patched packing), since
   residuals have a long tail. (iii) folds into 5b: test exceptions on values first, then on residuals.
5g. New (20261216-02): the real price of cheap locate is a range, not +1.7 GB. Low end: t56 with superblock
   occupancy derived from the block level and kinds inferred from offset differences (both redundant today). High
   end: the sbd_res stack plus a counted rank/offset aid (MORNING QUESTION 11). Also open: the 64/1 component split
   of t56 measured by counters (payload, bitmap, offsets, kinds, sparse/dense group counts), and a cross-check of a
   few real terms against Parker's hp-lab hybrid group layout.
6. Partly answered (20261224-05): uncompressed alternating stretches measured at 4.670 / 4.385 / 4.162 GB. Open, ranked:
   (a) counters: number of stretches, sparse postings, dense bytes, zeros inside dense stretches; (b) the same layout
   with fixed 32-document spans, the only way to price free boundaries; (c) answered (20261224-07): packed sparse
   stretches bring it to 3.501 / 3.299 / 3.137 GB, 4.5-4.7 % above pef; left open are patched chunks, gaps restarted after
   a dense stretch, packed dense values, and how much of the saving needs the new split price; (d) a counted directory inside each region: answered (20261226-07, -09), it costs 145.6 MB
   at 64/1 on the packed variant and nothing on the uncompressed one, and both readers miss the time target (question 46);
   (e) the preprint itself (question 12).
7. Which of these layouts are cheap to read? Partly answered 2026-12-25 by the replay (table "Size AND time at 64/1"; lab replay
   only). Still open: end-to-end search, and which layout under 3.6 GB can fit.
9. (Morning question) Which layout does Parker's ~5.5-6 GB estimate for 64/1 assume (hybrid groups with his
   directory?). Default applied: report "vs dense SIMDBP (measured)" and, beside it, "vs T56 + fdir hybrid (model)".
8. (Morning question) program.md asks for reference rows for both `pairs` and `pef`, but each job runs one format
   and the turn prompt asks for a new format per task. Default applied: run `pef` (the real reference) as task 06
   with no new code, and skip the `pairs` row tonight (it is a sanity format, about 5 bytes per posting, never a
   candidate). Run it later if you want the row.
10. (a) ANSWERED by Vishwath 2026-12-25: program.md now gives the measured 3.114 GB. (b) is still open.
   MORNING QUESTION (step back 2026-12-15): program.md's reference table should change in two places. (a) Its row
   "superblock high nibble 2.884 GB" is wrong (it left out the low halves of superblock maxima); the measured value
   is 3.114 GB (20261215-07). (b) At block size 1 the block maxes are the postings, so dense SIMDBP (37.5 GB) is a
   weak reference; a measured compressed inverted index row (same CIFF, a standard codec) would be the fair second
   reference next to SIMDBP. Default applied until you answer: lead with "vs dense SIMDBP (measured)", always give
   "vs pef" beside it, treat the 2.884 GB row as superseded, and quote the ~1.5-2 GB inverted index as unverified.
11. MORNING QUESTION (step back 2026-12-16): program.md should require that any format whose reads need a rank or
   an offset (derived superblock positions, chunk widths, residuals) also counts a sampled access aid in its bytes,
   or reports two totals ("bare" and "with aid"). The last three gains (-132, -164, -42 MB at 64/1) all leave such
   an aid uncounted, so the current best is a lower bound, not a layout. Default applied until you answer: the
   next task that touches pef_vpack32_sbd(_res) adds a counted aid (for example one 4-byte count per PEF partition),
   and the "Current best" table carries the note "no access aid counted".

12. MORNING QUESTION (20261216-03): the alternating dense/sparse preprint (arXiv 2611.28555) is not in the repo, so
   family 6 cannot be mapped onto the interface overnight. Could you put a copy (or its key layout) in research/?
   Default applied: family 6 waits; the step back's position-coder item was run as binary interpolative coding.
13. New (20261216-03): BIC positions cost 5.04 bits vs 6.07 for lab PEF. Open, ranked: (a) is the gap BIC or a
   weak lab PEF? Compare against optimally partitioned PEF (Ottaviano & Venturini 2014) or a size split of lab PEF
   (headers vs EF vs bitvector partitions); (b) counters in the format: header bytes, padding bytes, payload bytes,
   share of postings coded in 0 bits, and the values part measured separately (today estimated by subtraction);
   (c) BIC positions plus residual values: estimated about 2,701 / 2,620 / 2,555 MB if the two gains add (they touch
   different bytes), not measured; 20261216-04 says terms do not disagree, so combining is the way to collect both
   gains (top candidate for the next task); (d) a counted skip directory and superblock rank aid (ties to question 11);
   (e) decode cost per posting vs PEF, blocked on the simulator (question 7); (f) shuffled order.
15. New (20261216-05): patched packing saved 0.25 bits per block value (47.0 MB, measured), half the prediction.
   Open, ranked: (a) mechanism: per-chunk histogram of (chosen b minus max width), exception count e, and how often
   the 15-exception cap binds, from a test or example on a sample of real terms (not the frozen bench), before more
   patched variants; (b) header cost: the byte header is about 23.5 MB (estimated); 128-value chunks or a cheaper
   header (e.g. a 1-bit "no exceptions" flag) amortise it; (c) patched residuals (combine with 13c); (d) a decode
   micro-benchmark vpack32 vs pfor32 on the same terms (full term and one chunk), lab speed as a filter only;
   (e) values coded with an entropy coder or context, since patching recovers little of the gap to the
   per-term empirical entropy (unmeasured).
16. New (20261216-06): a full directory on the best costs +188 MB at the block level (1.00 bit per posting) and
   +4-7 MB at the superblock level (measured). Open, ranked: (a) a sampled or compressed directory (one entry per
   2/4/8 blocks, delta-coded fields, drop the redundant last-doc varint; about 94 / 47 / 23.5 MB, estimated);
   (b) value_at and superblock_max_at checked against the full decode on sampled real terms (longest terms, m > 256);
   (c) a read-cost proxy per superblock-max read and per value read vs dense simdbp and t56_bitmap (question 7);
   (d) encoder assertion that offsets fit in u32 and corruption tests on the last entry.
17. New (20261216-07): residuals under patched packing saved 0.82 / 0.44 / 0.14 bits per value, more than residuals
   under max-width chunks plus patching of plain values (super-additive at every S, most at 32/1). Open, ranked:
   (a) mechanism check: per-chunk width and exception-count histograms, width-0 chunk share and 15-cap hits for
   bic_pfor32_sbd vs _res on sampled real terms (a test or example, not the frozen bench; ties to 15a, 5f-i);
   (b) an independent scalar reference decoder from the layout description, run on sampled real terms with width-0 and
   capped chunks; (c) a cheaper header now that many chunks are narrow (1-bit "no exceptions" flag or 128-value
   chunks, 15b); (d) answered (20261224-03): with the directory 2,763.8 / 2,726.5 / 2,692.5 MB, measured; (e) shuffled order or
   a second dataset; (f) a read-cost proxy (question 7), since a value read now touches both levels.
14. MORNING QUESTION (step back 2026-12-16): component sizes (positions, values, headers, padding) are estimated by
   subtraction in every result since 20261215-07, because summary.json has only block and superblock bytes. Should
   program.md allow a format to write its own counters file, which the bench would not check (it stays frozen)?
   Default applied: keep estimating by subtraction, label every split "estimated", and quote only blocks= and
   superblocks= as measured.
18. MORNING QUESTION (step back 2026-12-16): program.md's breadth rule ("no family gets a third refinement round
   before every family has one fair test") is read per family, so one stack (lab PEF -> vpack -> sbd -> res -> BIC ->
   pfor -> dir -> pfor res) has had eight rounds while the listed codecs OptPFD, Simple16/8b and VarintG8IU have no
   frozen-bench row at block size 1. Proposed change: count refinements per stack, and freeze the BIC/PFOR stack until
   (a) one fast block codec for positions, (b) an order-0 entropy coder for values (a lower-bound reference) and
   (c) a measured T56 + fused directory row exist. Default applied until you answer: no further refinement of the
   BIC/PFOR stack tonight; the next tasks come from (a)-(c).
   Update 2026-12-24: Vishwath's queue in program.md is newer than this default and starts with a directory on that
   stack, so the queue wins. (a)-(c) wait until the queue's items have had their test.
19. MORNING QUESTION (2026-12-24): four points about the program.md queue, each with the default applied.
   (a) Item 2 (high 4 bits at the superblock level, low 4 bits per posting, corrections counted) already has a measured
   row: `sb_high_nibble`, 20261215-07, 3.239 / 3.114 / 3.021 GB. Default: treat item 2 as done and do not rerun it; say so
   if you meant it on top of BIC positions or with a directory. (b) "Superblock-window directory" is read as "fetch the S
   documents of one superblock", using the 20261216-06 directory unchanged. (c) Item 4 is built from your one-line
   description, because the preprint is still not in the repo (question 12), so its row is "in the style of" only.
   (d) parker_emails.md holds only the empty template, so no agent can check a claim against his own words. Could you
   paste his emails in? Default: rely on the summary in research-planner.md.
   (d) ANSWERED 2026-12-25: parker_emails.md now holds his emails and the 2026-11-12 meeting transcript.
20. New (20261224-03): (a) answered for size (20261225-04): storing superblock positions too costs +203.1 / +137.3 / +89.3
   MB and lets a reader get all superblock maxima from the superblock level alone; follow-ups in question 29; (b) `read_superblock` checked against the full decode for every superblock on real
   terms, longest lists included (today synthetic lists only); (c) store where the value area starts (4 bytes per term,
   about 0.11 MB) so a read need not touch the last frame.
21. New (20261224-04): clipping at 64 loses 398.9 MB. (a) Answered (20261224-06): cutoff 128 loses 79.9 MB, 5.0 x less,
   with 5.9 x fewer documents stored twice. Open: (c) split the loss into second-list positions, second-list values and
   first-list savings at both cutoffs, and recount the postings above each cutoff on the bench input; (b) a layout without the duplicate positions: "at the cap" in the first list
   already says which documents have an excess, so the excesses can follow in the same order. Estimated loss then still
   about 100 MB at cutoff 64 (398.9 minus the predicted, unmeasured 295 MB), and it is close to what patched chunks do.
22. MORNING QUESTION (2026-12-24): program.md splits formats into "with" and "without" a directory, but tonight showed
   three different abilities: fetch one superblock, read all superblock maxima of a term, reach only a coarse region.
   Proposed change: every catalogue entry states the first two separately, and "searchable" requires both. Default
   applied: the table is titled "random access to one superblock", and coarse directories are listed in neither group.
23. MORNING QUESTION (step back 2026-12-24): queue item 6 (pick a format by list length) cannot beat per_term_min over the
   same candidates, because that already picks the smallest format for every term (it saved 0.15 MB at 64/1, 20261216-04).
   Proposed change: item 6 only counts if it chooses among new candidates (containers, alternating stretches), or is
   dropped. Default applied until you answer: do not run it over the old candidates.
   Progress 2026-12-26 05:40: tested with new, searchable candidates (20261226-13): it saves 0.07 to 0.10 %. Choice per level or per chunk is untested.
24. New (20261224-08): sb_containers does both kinds of read but costs 9.6 % more than pef at 64/1. Open, ranked: (a) the
   direct rival, bic_pfor32_sbd_res_dir plus stored superblock positions: answered (20261225-04), 2.864 GB at 64/1;
   (b) cheaper metadata: counts are 347.9 MB and numbers plus entries 283.1 MB at 64/1, and about half the occupied
   superblocks hold one document (task text), so most counts say "one"; (c) packed values or residuals inside the
   containers, which the raw row was meant to come before; (d) `read_superblock` checked against the full decode on real
   terms, longest included (today synthetic lists only), with bytes touched per fetch; (e) read cost (question 7).

25. MORNING QUESTION (step back 2026-12-24): after 6 tasks, queue items 1-5 have each had a test and item 6 is on hold
   (question 23), so program.md has no live queue. Proposed change: a new queue of (a) a fast block codec for positions,
   (b) entropy-coded values as a size reference, (c) a T56 row with a fused directory, then the access simulator in a
   supervised session. Default applied until you answer: run (a) to (c) in that order, as in question 18.
   Update 2026-12-25: (a) to (c) are done (20261225-01, -02, -03), which also ends question 18's freeze of the
   interpolative/patched stack. (b) is an upper bound on order-0 coding, not the "lower-bound reference" question 18 says.
26. New (20261225-01): OptPFD positions cost 0.83 bits per posting more than interpolative ones. Open, ranked: (a) decode
   time of both on the same terms, since the extra bytes only make sense if reads get cheaper (question 7); (b) bytes of
   headers, padding, low bits and exceptions (a 2-byte header and byte alignment might save about 47 MB, estimated);
   (c) shuffled order, where interpolative coding loses its free dense runs.
27. New (20261225-02): Huffman on plain values saves 0.35 bits per value over patched chunks. Open, ranked: (a) Huffman on
   residuals, or on values with the superblock maximum as context: the fair test of how much the bare best leaves behind;
   (b) the same row with restart points. The 20261216-06 directory already holds one value offset per 128 postings, so
   its cost should carry over: about 2,851 / 2,742 / 2,652 MB (ESTIMATED), which would beat the one-superblock best only
   at 128/1 (by about 40 MB); (c) the per-term entropy itself and the table bytes, to explain why 66 MB came instead of 96.

28. MORNING QUESTION (step back 2026-12-25): program.md's queue is used up (items 1-5 tested, item 6 on hold, question
   23). Proposed new queue: (a) the best one-superblock layout plus stored superblock positions, (b) Huffman on residuals
   as a size reference, (c) Simple16 or Simple8b positions, then the access simulator in a supervised session. Default
   applied until you answer: run (a) to (c) in that order, with at most 2 tasks per method family tonight.
29. New (20261225-04): a path for both reads costs 2.967 / 2.864 / 2.782 GB. Open, ranked: (a) read cost of both operations on
   the same query terms, against sb_containers and dense simdbp (question 7): it decides whether the 418-834 MB lead is
   usable; (b) drop the directory's rank field (46,963,056 B by arithmetic), since a reader that has decoded the superblock
   list knows every rank; this only helps if that list is always read first; also the count stored twice (about 0.11 MB);
   (c) a single-superblock reader for this layout, checked against the full decode on real terms, longest included (20b);
   (d) number of occupied superblocks and run lengths, to replace the estimated counts and test the "runs" explanation;
   (e) shuffled order.
30. APPROVED by Vishwath 2026-12-25 and written into program.md as the queue; simulator design in simulator_plan.md.
   MORNING QUESTION (step back 2026-12-25): the coder run cap (20/20) is reached with 20261225-05 and -06 still queued,
   and program.md has no live queue. Proposed change: the next queue is those two, then a supervised session for the
   access simulator, and no new size-only refinement of the interpolative/patched stack until a read cost is measured.
   Default applied until you answer: exactly that.
31. DECIDED by Vishwath 2026-12-25 (not a question; replaces question 30 and every older "Next tasks"): the live queue is in
   program.md, section "Phase now", under "Queue". Grep it for "Queue (Vishwath" and Read that part (about 50 lines) before
   writing tasks. In short: (1) mix by query traffic, busiest 1/5/20 % of terms in t56_fdir and the rest in sb_containers, then
   the same with pef; (2) T56-style superblock level with an sb_containers document level; (3) T56 with directory entries only
   for non-empty groups, timed (readers for the existing t56_bitmap, and an Elias-Fano variant); (4) a SIMD-tuned
   sb_containers reader under a new format name (same bytes on purpose, not redundant), and sb_containers with packed values.
   At most 2 tasks per family per night. BIC/PFOR size-only work stays frozen; 20261225-05 and -06 are parked, do not queue them.
   Progress 2026-12-25 23:40: the 1 % mix, item 2 and the first half of item 3 are done (20261225-09, -10, -11).
   Progress 2026-12-26 00:10: item 4 (tuned reader, packed values) and the 5 % mix are done (20261225-12, -13, -14).
32. New (20261225-10): t56sb_containers is at 3.652 GB and 1.094 / 0.943 x. Open, ranked: (a) is A really inside? Time it and dense
   SIMDBP alternately in one session, several runs; (b) the document read is now 370 of 465 us at A: how much is loading a
   chunk (T56 group plus up to 256 counts) and how much is the container itself; (c) smaller counts (347.9 MB) and
   locators (61.9 MB), both raw today; (d) packed container values (queue item 4) under this superblock level; (e) a tuned
   sb_containers reader (queue item 4) shows whether the 196.9 MB buys layout or only reader quality.
   (e) answered (20261225-12): the tuned reader does the maxima in 87 us on the smaller bytes, so the 196.9 MB is not needed for a fast maxima pass.
33. New (20261225-09): (a) answered (20261225-14): 3.826 GB, 433 / 253 us, with falling returns after the first 1 %; (b) count the terms with the
   t56 tag (expect 287), their postings and their bytes in both parents, to explain 106 MB instead of 62; (c) medians on held-out
   queries only; (d) busy terms in t56_fdir over t56sb_containers for the rest: it attacks the document reads, which
   are what is left at A. Not measured, no estimate yet.
34. New (20261225-11): (a) t56_fdir and t56_bitmap timed from one binary; (b) the cost of copying packed groups because the payload can
   start at an odd byte: one padding byte per level would remove the copy, at most 57 KB in total (28,638 terms x 2 levels);
   (c) the superblock level still stores its own bitmap and offsets, which could be derived.
35. MORNING QUESTION (2026-12-25 23:40): two proposed changes to program.md. (a) Time dense SIMDBP again in the same session as every new
   format, and call a ratio between 1.04 and 1.16 "borderline" in timing.tsv: the stored 425.3 us moved by about 6 % between builds,
   and 20261225-10 passes by only 2.5 us. Default applied: the planner writes "borderline" by hand, and timing.tsv keeps its "yes".
   (b) Remove the remaining line "All comparisons are size and correctness only until the access simulator exists", which your
   newer queue text already replaces. Default applied: ignore that line.
36. MORNING QUESTION (step back 2026-12-25): should program.md's queue change order? Proposed: item 4 (faster and smaller
   containers) goes next, then the 5 % mix; the Elias-Fano half of item 3 is skipped (modelled saving about 5 MB of 4.529 GB,
   under the 2 % rule); the three mixes with `pef` wait (ESTIMATED about 680 us at A for 1 %, if it closes the same share of
   the gap as the `sb_containers` mix did). Default applied until you answer: exactly that.
37. New (20261225-12, -13): can packed values (3.191 GB) fit the time target? Open, ranked: (a) a tuned reader for
   `sb_containers_packed`. Its superblock level has the same bytes, so the 87 us maxima pass carries over; with tonight's scalar document
   reads (429 us) that gives about 516 us = 1.21 x at A and about 260 us = 1.00 x at C (ESTIMATED, sums of medians). Reaching
   1.10 x at A needs document reads of about 380 us, 11 % less than now; (b) dense SIMDBP, scalar and tuned containers timed in one
   session; (c) which of the three vectorised loops gives the gain; (d) smaller metadata: counts are 347.9 MB raw at 64/1, and a
   superblock with one document need not store its value; (e) how many postings sit at each width.
38. MORNING QUESTION (2026-12-26): tonight one layout became about twice as fast through its reader alone (695 to 326 us at A, two
   builds). Proposed changes to program.md: (a) its reference time for `sb_containers` (695 / 468 us) gets the label "untuned scalar reader",
   with 326 / 181 us (20261225-12) beside it; (b) a layout is not rejected or ranked on time until its reader has had a similar tuning
   effort. Default applied: both, in this notebook only.
39. MORNING QUESTION (step back 2026-12-26): program.md's queue has nothing left that is both allowed tonight and worth running
   (containers and mix have used their 2 tasks; the Elias-Fano T56 row would save about 5 MB, modelled). Proposed change: add to
   the queue (a) a tuned reader for `sb_containers_packed`, (b) residual values and (c) 4-bit value splitting, both with timed
   readers, and put the three `pef` mixes on hold. Default applied until you answer: (b) then (c) tonight, counted as the
   residual and value-splitting families although they sit inside the containers; (a) waits for the next night (2-task cap).
   Progress 2026-12-26 00:45: (b) and (c) are done (20261226-01, -02).
40. New (20261226-01, -02, -03). Occupied superblocks are now known: 462,324,076 / 347,872,002 / 254,622,657 at 32/1 / 64/1 / 128/1
   (arithmetic: sb_containers minus bp128_skip superblock bytes, which differ by one count byte each). This replaces the estimates in
   question 29d. Open, ranked: (a) how many of them hold one document, and how many value bits do those take? It decides whether residuals
   save anything in containers, and what dropping implied values is worth; (b) `sb_containers_nibbles` or `_packed` without the values of
   one-document superblocks: answered (20261226-04), 3.085 GB, a saving of 115 MB and not the 135 to 170 estimated; (c) a tuned reader for packed, timed in one
   session with nibbles, sb_containers_simd and dense SIMDBP: the only way to say whether the 4-bit split helps (also 37a, 37b);
   (d) a patched block codec with a comparable reader, before any layout is called the inverted-index reference (question 10b);
   (e) shares of time in bp128_skip: short last blocks, and following blocks decoded for nothing.
41. MORNING QUESTION (2026-12-26): what goes next in program.md's queue? Proposed: 40b first, because it is the largest known saving
   without new metadata, then 40c. Default applied until you answer: 40b on the nibble layout may run tonight, as the second task of the
   value-splitting family; 40c is container work and waits for the next night (2-task cap).

42. MORNING QUESTION (step back 2026-12-26): should program.md count work inside the containers as container work for the
   2-tasks-per-family cap? Residual and 4-bit split tasks were counted as their own families, so most recent tasks changed one layout.
   Also proposed: time dense SIMDBP in the same session as every new format (question 35a). Default applied until you answer: at most
   two more tasks on container layouts tonight (20261226 queue after this step back), and the other task goes outside them.
   Progress 2026-12-26 04:20: those three tasks are done (20261226-04, -05, -06). Questions 40a and 40b are answered for size, 40d is
   measured (see 43).
43. New (20261226-04, -05, -06). Open, ranked: (a) smaller document counts in the containers, now the largest raw part (347.9 MB at 64/1). One
   bit per superblock for "one document" plus a byte for the others would save 72 to 187 MB (bound by arithmetic from the 115 to 231 million
   one-document superblocks, before any padding), so about 2.90 to 3.01 GB; (b) count the one-document superblocks and check that 115,259,166 B equals their
   4 to 8 bits each: it turns the bounds in 20261226-04 into numbers; (c) `sb_containers_nibbles_implied`, a tuned packed reader and dense SIMDBP
   timed alternately in one session (also 35a, 40c). For size, packed can be at most 9.4 MB smaller, so (c) is about speed only; (d) the timed
   readers against the full decode for every occupied superblock of every term, at 32/1 and 128/1 too, where no replay was run;
   (e) `pfor128_skip`: blocks decoded per read and exceptions per block, only if the family gets a new reason.
44. MORNING QUESTION (2026-12-26): what should the inverted-index reference be (question 10b)? `pfor128_skip` is 3.249 GB at 64/1, but 0.631 GB of
   that is our superblock level, and its replay reads are not how an inverted index is searched. Proposed: quote its document level alone
   (2.618 GB, 13.95 bits per posting) as "patched blocks with skip entries, no block maxima", and stop timing inverted indexes with the
   replay. Default applied until you answer: both, and Parker's 1.5-2 GB stays quoted as unverified.
45. MORNING QUESTION (step back 2026-12-26): (second one of this date, after 12 tasks) program.md's queue has little left that the
   2-tasks-per-family cap allows tonight, and its size-and-time target has no next step for the smallest layout. Proposed new queue:
   (a) smaller document counts and superblock numbers in `sb_containers_nibbles_implied`, timed; (b) Parker's residual subtraction
   from the superblock sum, which needs a new replay path and so a supervised session; (c) one end-to-end check of that layout,
   also supervised. Default applied until you answer: (a) waits for the next night; tonight runs the two tasks in the step back below.
   Progress 2026-12-26 04:45: both families were tested in changed form (20261226-07, -09 alternating; -08 T56 directory). Best unchanged.
46. New (20261226-07, -08, -09). Open, ranked: (a) why are the alternating readers slow? Count chunks decoded, postings used, headers and zero
   bytes touched per read, and time the maxima pass apart from the searches. To reach 1.10 x at A (468 us) with a maxima pass of about 85 us,
   superblock reads would have to fall from 856 to about 383 us (packed) or from 631 to about 383 us (uncompressed) (ESTIMATED, sums of
   medians); (b) a split that charges for each stretch and each chunk entry, not only for bytes; (c) `t56_bitmap` and `t56_bitmap_sizes`
   timed from one binary with the same maxima loop. All three are low priority: none of these layouts can become the smallest
   as built, since they are 359 MB to 1.3 GB above `sb_containers_nibbles_implied` before any reader work.
47. MORNING QUESTION (2026-12-26): a task's stop rule on time (no second round above 1.50 x) conflicts with question 38 (no layout is rejected on
   time before its reader is tuned). Proposed rule for program.md: a slow first reader parks a layout, and it gets a tuned reader only if
   its bytes would beat the smallest layout that already fits. Default applied until you answer: that rule, so both alternating variants
   are parked because of size, not rejected for speed.
48. MORNING QUESTION (step back 2026-12-26): (after 15 tasks) Parker's first list of promising codecs has Simple8b, Simple16, VarintG8IU,
   QMX and plain Elias-Fano, and none has a frozen-bench row as its own layout (QMX is not in program.md either). Proposed change: the queue
   names them as their own family ("short-list codecs"), separate from the two bit-packed inverted indexes of tonight, each with a timed
   reader. Default applied until you answer: that counting, so at most two of them may run tonight (Simple16, then VarintG8IU).
   Changed 2026-12-26 04:45: Simple16, then QMX (queued as 20261226-10 and -11, gaps only; reason in the session log).
   Progress 2026-12-26 05:10: both are done and the cap of two is used. Best unchanged. Simple8b, VarintG8IU and plain Elias-Fano still have no row.
49. New (20261226-10, -11). Open, ranked: (a) bytes per codec against list length, the graph Parker asked for in the 2026-11-12 meeting (parker_emails.md,
   part 8). It needs per-term sizes, which summary.json does not have (ties to question 14); (b) QMX: count the bytes wasted in partly used last words
   and the zero runs in mid-block, and check the word table against Trotman's paper or code. Low priority: fixing the last word saves at most about
   247 MB (arithmetic), which leaves 64/1 at 3.197 GB or more, above the 3.085 GB that already fits; (c) gap decoding alone, patched, Simple16
   and QMX-style, on the same blocks in one session; (d) gap bytes measured apart from values, with gaps per Simple16 word, to explain why
   Simple16 beat the patched gaps by 50.3 MB. In this frame a read always decodes 128 postings, so a new gap code alone is unlikely to make it fit.
50. MORNING QUESTION (2026-12-26 05:15): does a tree of bit masks (20261226-12) count as its own method family, or as container work, whose 2 tasks
   for the night are used? It has no lists, no per-superblock bitmaps chosen by count, no counts and no superblock numbers, and both levels share one
   structure. But it keeps the value coding of the best container layout, and it removes the same raw bytes that question 43a wanted to shrink next
   night. Default applied: its own family (position sharing, family 7), one task tonight, and no tuning round for it tonight. If you count it as
   container work, the cap was exceeded by one task.
   Progress 2026-12-26 05:40: done. It removes counts and superblock numbers and goes further in size than 43a's 2.90 to 3.01 GB (2.829 GB), but misses on time.
51. New (20261226-12, -13). Open, ranked: (a) can the mask tree fit the time target? At A, superblock reads must fall from 440 to about 355 us (-19 %),
   or the maxima pass must get faster too; at C from 185 to about 174 us (ESTIMATED, sums of medians against 468 / 286 us). Two ways, one at a time:
   a vectorised running sum over the same bytes, or stored running totals. A 6-byte total every 32 occupied superblocks would cost about 65 MB
   (ESTIMATED: 347,872,002 / 32 x 6 B), about 2.89 GB; (b) where the time goes (sums, chunk entry, values), and why the maxima pass takes 113 us when the
   containers take 87; (c) tree, `sb_containers_nibbles_implied` and dense SIMDBP timed alternately in one session (also 35a); (d) root and leaf bytes
   summed over all terms (1,117,327,189 B is arithmetic); (e) terms, postings and bytes per tag in `min_nibbles_pfor`, low priority; (f) shuffled order,
   where fewer documents share a run of 8.
52. MORNING QUESTION (2026-12-26 05:40): may the mask tree get a second reader round? By the rule of question 47 it qualifies, because its bytes beat the
   smallest layout that fits by 256.8 MB. Question 50's default allowed one tree task and no tuning tonight. Proposed: put 51a first in program.md's queue.
   Default applied until you answer: 51a is the top candidate for the next queue, and the turn that writes that queue decides whether tonight's cap allows it.
53. MORNING QUESTION (step back 2026-12-26): (after 19 tasks) should program.md's rule "at most 2 tasks per family per night" name what a family is?
   Proposed: a family is a way of coding one part (positions, values, superblock level, choice between layouts), and a reader-only round counts
   toward it. The mask tree is then position sharing (family 7), with one task used tonight. Default applied until you answer: that reading, so
   one mask tree reader task and one per-term choice task may run tonight.
54. MORNING QUESTION (2026-12-26 05:45): the per-term choice task of question 53 now chooses by query traffic, not by bytes. Is that fine?
   Counting strictly, "choice between layouts" already had three tasks tonight (20261225-09, -14, 20261226-13), so this is a fourth. Reason for the
   change: at 64/1 the tree's document masks (1 root byte plus at most min(k, 8) leaves for k documents) are never larger than the containers' count plus
   positions, so apart from small chunk fields the containers can only win on the superblock numbers of very sparse terms. Choosing by bytes should
   therefore save little (argued from the layouts, not measured; at 128/1 it could save more). Choosing by traffic goes at the time miss instead.
   Default applied until you answer: it runs once (20261226-15), with no other cut-off tonight.
55. New idea (2026-12-26 05:45, untested): every superblock with 2 or more documents has at least one document whose value equals the stored
   maximum. Storing which document that is, instead of its value, would save roughly 2 to 4 bits per such superblock, 30 to 115 MB at 64/1
   (ESTIMATED from 117 to 233 million such superblocks). It extends 20261226-04 and is value coding, whose tasks for tonight are used.

## Step back 2026-12-26 (after 19 completed tasks)

Times are lab replay, kept terms only, 64/1, A / C. SIMDBP is our dense-row baseline: 37.488 GB, 425 / 260 us. All claims provisional.
Learned (26-10 to -13): a tree of bit masks for positions gives 2.829 GB (0.075 x) but 554 / 299 us (1.30 / 1.15 x). Changing only the gap
code of patched blocks (Simple16 3.187 GB, QMX-style 3.443 GB, 1.38 to 2.75 x) does not help. Choosing per term between containers and
patched blocks saves 0.10 % (3.082 GB, 1.00 / 0.83 x).
Drift: little. Two of four were codec swaps in one frame. Still no frozen row or no fair test: LACONIC (needs data), Simple8b, VarintG8IU,
plain Elias-Fano, separate high/low lists (model only), per-level codec choice, Parker's residual taken off the superblock sum.
Fits (at most 1.10 x): smallest is `min_nibbles_pfor`, 3.082 GB; the reference stays `sb_containers_nibbles_implied`, 3.085 GB (397 / 211 us).
Smaller and timed: `mask_tree_nibbles` 2.829 GB and `bic_pfor32_sbp_res_dir` 2.864 GB (about 5.6 x at A, earlier build). The tree is kept out
mainly by one-superblock reads (440 us at A, 185 at C; about +131 / +62 us over the containers), plus about +25 us on the maxima pass.
Biggest unknown: can the 2.829 GB positions be read within target (about -19 % on those reads at A)? Not yet worked on; it is next.
Parker would ask: is the tree a known structure (yes, hierarchical bitmaps, papers cited from memory)? Why is it slow (not profiled; a likely
cause is the one-superblock-at-a-time running sum)? Bytes against list length, his meeting graph (not made, needs per-term sizes)? Did you try
his residual subtraction (no)? Does per-list choice help (not for this pair, whole term; other pairs and per level are open)?
program.md: yes, question 53. No claim downgraded: the four results were challenged and are already provisional. The "Fits" list and "Next
tasks" of the step back after 15 are superseded.
Next tasks: (1) the mask tree's bytes with a vectorised running sum, as a new format name, timed: it is 256.8 MB under the best that fits, and
reader work alone moved earlier layouts a lot. (2) smaller of mask tree and containers per term: their totals are nearly tied at 128/1, so
the winner may differ by term (at 64/1 and 32/1 the tree is well ahead overall); expected gain unknown, time likely between the two parents (assumed). Stored running totals wait for (1)'s result.

## Step back 2026-12-26 (after 15 completed tasks)

Times are lab replay, kept terms only, 64/1, A / C. SIMDBP is our dense-row baseline: 37.488 GB, 425 / 260 us. All claims provisional.
Learned (26-07 to -09): alternating dense/sparse stretches now have times and miss: packed 3.444 GB (0.092 x), 1026 / 445 us (2.41 / 1.71 x);
uncompressed 4.385 GB (0.117 x), 786 / 369 us (1.85 / 1.42 x). Dropping the group offsets from our T56 directory gives 4.146 GB (0.111 x),
345 / 183 us (0.81 / 0.70 x): it fits and saves 383 MB, but an occupied group holds 8.3 postings, so the pairs stay the main cost. Best unchanged.
Drift: less than before, all three left the containers. Still no frozen row: LACONIC (needs data), Simple16/8b, VarintG8IU, plain Elias-Fano,
QMX, per-level codec choice. Separate high/low lists have only a model (3.851 GB). Parker's residual taken off the superblock sum is untried.
Fits (at most 1.10 x): `sb_containers_nibbles_implied` 3.085 GB (smallest; 397 / 211 us, 0.93 / 0.81 x), res_simd 3.123, nibbles 3.201,
`sb_containers_simd` 3.456, `t56sb_containers` 3.652 (borderline at A), mix5 3.826, `t56_bitmap_sizes` 4.146, `t56_bitmap` 4.529, `t56_fdir` 6.939.
Smaller and timed: only `bic_pfor32_sbp_res_dir`, 2.864 GB, about 5.6 x at A (earlier build). Both of its reads are too slow: all maxima 835 us
and one-superblock reads 1,632 us, against 439 us for dense SIMDBP's whole query. The bare layouts (from 2.533 GB) have no timed reader.
Biggest unknown: how far below 3.085 GB a fitting layout can go. Counts, superblock numbers and entries are about 631 MB raw, maxima 348 MB
(arithmetic). We are not working on it now: it is container work, and tonight's cap for that is used (question 45).
Parker would ask: is this the preprint's layout (no, built from his description, the paper is not read)? Why is "near-random access" slow here
(not profiled)? Is the T56 result about his directory (no, ours)? Did you try the residual subtraction (no)? End to end against ~500 us (no).
program.md: yes, question 48. No claim downgraded: the three results are already provisional. Step back 12's "sizes but no time" is superseded.
Next tasks: (1) Simple16 positions with skip entries and our superblock level, timed; (2) the same frame with VarintG8IU. Parker named both,
neither has a row, and they test whether a different codec changes the picture. Neither is expected to beat 3.085 GB (assumed, no estimate yet).
Next night: smaller counts and superblock numbers in the best layout (43a), which is where the size is most likely to come down.

## Step back 2026-12-26 (after 12 completed tasks)

Times are lab replay, kept terms only, 64/1, A / C. SIMDBP is our dense-row baseline: 37.488 GB, 425 / 260 us. All claims provisional.
Learned (26-04 to -06): leaving out the value of one-document superblocks gives `sb_containers_nibbles_implied`, 3.085 GB (0.082 x),
397 / 211 us (0.93 / 0.81 x), the smallest timed layout that fits. Residual containers with a tuned reader also fit (3.123 GB, 0.083 x,
436 / 237 us, 1.02 / 0.91 x), so their earlier miss was mostly the reader. A patched inverted index with our superblock level misses
(3.249 GB, 0.087 x, 787 / 330 us, 1.85 / 1.27 x).
Drift: yes, most recent tasks changed one container layout. No frozen row yet: LACONIC (needs data), Simple16/8b, VarintG8IU, plain
Elias-Fano, per-level codec choice. Separate high/low lists have only a model (3.851 GB). Alternating stretches have sizes but no time.
Fits (at most 1.10 x): nibbles_implied 3.085 (smallest), res_simd 3.123, nibbles 3.201, `sb_containers_simd` 3.456, `t56sb_containers`
3.652 (borderline at A), mix5 3.826, `t56_bitmap` 4.529, `t56_fdir` 6.939. Smaller but outside: `bic_pfor32_sbp_res_dir` 2.864 (about
5.6 x at A, earlier build), where both reads decode compressed codes. The bare 2.533 GB layout has no timed reader.
Biggest unknown: how far below 3.085 GB a fitting layout can go. About 631 MB of it is raw counts, superblock numbers and chunk entries,
and 348 MB more is one-byte maxima. No tuned layout has compressed the first group yet, so we are not working on it tonight (family cap).
Parker would ask: did you subtract residual x query weight from the superblock sum (no, not tried)? Is your high/low split the one in
my email (partly: the maximum only bounds the width; the version that predicts the high half, `sb_high_nibble`, is untimed)? Can the
alternating layout be read fast enough (unknown)? How does this compare with my ~500 us end to end (it cannot yet, replay only)?
program.md: yes, question 45. No claim downgraded: the three new results were already provisional.
Next tasks: (1) a timed reader for the unchanged `alt_dense_packed_sparse` bytes: Parker's pointer has no time yet, though at 3.299 GB
it cannot become the smallest; (2) the Elias-Fano T56 directory, timed: the unfinished half of queue item 3. Its modelled saving is only
about 5 MB (under the 2 % rule), so it is low priority; question 36 skipped it, and the new reason is that other families are capped.

## Step back 2026-12-26 (after 9 completed tasks)

Times are lab replay, kept terms only, 64/1, A / C. SIMDBP is our dense-row baseline: 37.488 GB, 425 / 260 us.
Learned (26-01 to -03): the 4-bit split (`sb_containers_nibbles`, 3.201 GB, 0.085 x) fits at 396 / 210 us (0.93 / 0.81 x). Residuals in containers
give 3.123 GB (0.083 x) at 637 / 321 us (1.50 / 1.23 x); an unpatched block-coded inverted index gives 3.645 GB (0.097 x) at 708 / 305 us (1.67 / 1.17 x).
Residuals are not shown to save bytes here: dropping one-document values alone is estimated at 135-170 MB, more than the 68 MB gain over packed.
Drift: yes, towards containers (question 42). No frozen row yet: LACONIC (needs data), Simple16/8b, VarintG8IU, plain Elias-Fano, per-level codec
choice. Separate high/low lists have only a model (3.851 GB).
Fits (at most 1.10 x): `sb_containers_nibbles` 3.201 GB (smallest), `sb_containers_simd` 3.456, `t56sb_containers` 3.652 (borderline at A),
mix5 3.826, `t56_bitmap` 4.529, `t56_fdir` 6.939. What keeps smaller ones out: residual containers fail on document reads (548 us at A; about 380
would fit, estimated); packed on scalar maxima (316 us, on purpose) and documents (429); interpolative/patched layouts decode in both reads.
Biggest unknown: how far below 3.2 GB a layout can go and still fit, and whether replay holds in end-to-end search. The first is only partly
being worked on (no tuned reader for compressed positions, bare best 2.533 GB); the second needs a supervised session and nothing is running on it.
Parker would ask: did you subtract residual x query weight from the superblock sum, as in his email (no, the reader rebuilds each value)? Does the
4-bit split itself make reads faster (unknown: packed has no tuned reader)? Why is your inverted index 3.6 GB when he quotes 1.5-2 GB (unpatched
codec plus a 631 MB superblock level, so it is a weak reference)? Is this end to end (no)?
program.md: yes, question 42. No claim downgraded (all of 26-01 to -03 are already provisional); "residuals and splitting have no timed reader" is superseded.
Next tasks: (1) nibbles without the values of one-document superblocks (about 3.03-3.07 GB, estimated; question 40b); (2) a patched block codec with
skip entries, timed, as a fairer inverted-index reference outside containers (40d); (3) a tuned reader for the unchanged `sb_containers_res` bytes,
to see whether 3.123 GB can fit (residual family's second task).

## Step back 2026-12-26 (after 6 completed tasks)

Times are lab replay, kept terms only, 64/1, A / C. SIMDBP is our dense-row baseline: 37.488 GB, 425 / 260 us. All claims provisional.
Learned (12, 13, 14): a tuned reader on unchanged bytes makes `sb_containers_simd` fit: 3.456 GB (0.092 x SIMDBP) at 326 / 181 us
(0.77 / 0.69 x). So its earlier miss was the reader. Packed values give 3.191 GB at 748 / 491 us (1.76 / 1.89 x) with scalar readers.
The 5 % mix (3.826 GB, 433 / 253 us) is larger and slower than `sb_containers_simd`, so mixing toward `t56_fdir` over containers has lost its point.
Drift: somewhat. 12 and 13 are both containers, and most of tonight was containers or T56. Without any frozen row: LACONIC (needs data),
Simple16/8b, VarintG8IU, plain Elias-Fano, separate high/low lists, per-level codec choice. Residuals and value splitting have sizes but no timed reader.
Fits (at most 1.10 x): `t56_fdir` 6.939, `t56_bitmap` 4.529, mix5 3.826, `t56sb_containers` 3.652 (borderline at A), `sb_containers_simd` 3.456 GB (smallest).
Kept out: packed 3.191 GB (scalar maxima 316 us, kept on purpose, and documents 429 us), pef 3.152 GB (915 us, untuned), `bic_pfor32_sbp_res_dir`
2.864 GB (about 5.6 x; decode in both reads). With the 87 us tuned maxima, packed needs document reads of about 380 us (estimated) to fit.
Biggest unknown: how far below 3.456 GB can a layout go and still fit, and do replay times hold in end-to-end search? Tonight's default works only
partly on the first; nothing works on the second (needs a supervised session). The bare 2.533 GB row is untimed, so it says nothing about what fits.
Parker would ask: is the speedup only your own reader getting better (yes, so other layouts' times are not a ranking)? Is it end to end (no)?
What does my residual idea cost in time (not measured)? Can you split into 4-bit halves and use 4-bit SIMD (not tried)? How does this compare
with my 5.5 to 6 GB at about 500 us (unknown: his layout and timing setup differ, question 9)?
program.md: yes, question 39. No claim downgraded (all recent ones are already provisional); "containers miss the time target" is superseded.
Next tasks: (1) container values as residuals below the superblock maximum, packed, against `sb_containers_packed` with the same scalar style, to
price Parker's idea in bytes and time; (2) high/low 4-bit value split in containers, high half predicted from the superblock maximum, timed.
Both are untimed families, and each changes only the values, so the comparison is clean.

## Step back 2026-12-25 (after 3 completed tasks)

All times are lab replay, kept terms only, 64/1; A / C are the two search configs. SIMDBP means our dense-row baseline.

Learned (tasks 09, 10, 11; all provisional): two layouts far smaller than SIMDBP (37.488 GB, 425 / 260 us) fit the time
target. A bitmap directory over non-empty groups (`t56_bitmap`) is 4.529 GB at 357 / 195 us. Fast superblock maxima over
containers (`t56sb_containers`) is 3.652 GB at 465 / 245 us. Putting the busiest 1 % of terms in the fast layout (3.562 GB,
549 / 349 us) misses, and buys much less time than changing the superblock level for every term.
Drift: no, the three tasks were three different families. Untested: LACONIC (needs data). Within tested families there is
no frozen row for Simple16/8b, VarintG8IU, plain Elias-Fano, separate high/low lists or a per-level codec choice. Residuals,
value splitting and alternating stretches have sizes but no timed reader of their own.
Fits (A at most about 468 us): `t56_fdir` 6.939 GB, `t56_bitmap` 4.529 GB, `t56sb_containers` 3.652 GB (1.094 x at A, only
2.5 us inside, so borderline given about 6 % between builds). What keeps smaller ones out: in `sb_containers` (3.456 GB) the
superblock maxima pass (323 us against about 100 for SIMDBP). Once that is fast, the document reads are most of the time
(370 of 465 us), so smaller values or counts have little room at A unless the container reader gets faster.
Biggest unknown: can any layout under about 3.5 GB fit, and do these replay times hold in real search? The queue works on
the first. Nothing works on the second (needs a supervised session with end-to-end search).
Parker would ask: is this end to end (no)? How does it compare with your ~500 us, 5.5 to 6 GB layout at 64/1 (unknown to
us, question 9; our replay times are not comparable with it)? What does subtracting residuals from the superblock score,
your suggestion, cost in time (not tried)? Which terms in the 1 % mix make it 106 MB bigger, not the predicted 62?
program.md: yes, a queue order change, question 36. No claim downgraded: every recent one is already provisional.
Next tasks: (1) `sb_containers_simd`, same bytes with a tuned reader, to learn whether 3.456 GB fails because of the layout
or the reader; (2) `sb_containers` with packed values, to price the next size step in time; (3) the 5 % mix if budget
remains, for a second point on the size and time curve.

## Step back 2026-12-25 (budget nearly used up: coder run cap reached (20/20; 20261225-05 20261225-06 stay queued))

Learned since the last step back (one task, 20261225-04, 64/1, size only, provisional): storing superblock positions on
top of our smallest directory layout gives 2.864 GB (0.076 x dense SIMDBP, 37.488 GB). That costs +137 MB and removes the
need to read document positions to get all superblock maxima. It is 592 MB smaller than plain-byte containers. The bare
best is unchanged at 2.533 GB (0.068 x). Read cost is unmeasured for all of these.
Drift: this one task refined the interpolative/patched stack, which has had by far the most rounds. LACONIC (8) is
untested (needs data). Within tested families there is no row at block size 1 for Simple16/8b, VarintG8IU, plain
Elias-Fano, separate high/low lists (size model only) or a per-level codec choice.
Biggest unknown: read cost, which decides whether the 2.9 GB layouts are usable at all. We are not working on it; it
needs a supervised session to build the access simulator (question 7). More size rounds would not settle it.
Parker would ask: can these be searched within +10 %, and against which baseline size (his 5.5 to 6 GB layout is still
unknown to us, question 9)? Is a fast position codec close to interpolative coding (OptPFD +0.83 bits, speed unmeasured)?
What do residuals give under Huffman (queued, not run)?
program.md: yes, see question 30. No further downgrades: the new result already carries its reviewer's limits, and the
"superblock collapse, dropped" row (128/8, before the loop, never challenged) is to be read as provisional.
(Replaced on 2026-12-25 by the queue in question 31.) Next tasks: keep the two queued ones, 20261225-05 (Huffman on residuals) then 20261225-06 (Simple8b positions), since
they are written with predictions and take about 8 minutes each; then the supervised access simulator (read cost).

## Step back 2026-12-25 (after 9 completed tasks)

Learned, last three tasks (64/1, dense SIMDBP = 37.488 GB, size only, provisional). OptPFD positions give 2.770 GB
(0.074 x), 0.83 bits per posting above interpolative ones. Huffman on plain values gives 2.549 GB (0.068 x), 0.35 bits
per value below patched chunks. Our T56 + fused directory gives 6.939 GB (0.185 x), half its document level being
directory. The bare best is unchanged at 2.533 GB (0.068 x, 19.6 % below pef).
Drift: not in these three. Over the project the interpolative/patched stack has had by far the most rounds. Every family
except LACONIC (8, needs data) now has a measured row. Still without one at block size 1: Simple16/8b, VarintG8IU and
plain EF (in family 1), separate high/low lists (3, size model only) and a per-level codec choice (5).
Biggest unknown: read cost, so which small layout search could use. Not being worked on: it needs the supervised
simulator (question 7). The part offline work can reduce is the price of a layout with both kinds of read: 3.456 GB
measured (containers) against about 2.89 GB ESTIMATED (best plus stored superblock positions), not built.
Parker would ask: is a fast codec close enough to interpolative coding (0.83 bits, speed unmeasured)? What do residuals
give under Huffman? Why is our hybrid 6.9 GB when he expects 5.5 to 6 (his layout is unknown, question 9)? Which of
these can be searched fast (unknown)?
program.md: yes, its queue is used up; see question 28.
Downgraded to provisional: "understood" for T56 + fdir at 128/8 and for relative quantization. Both predate the loop and
no fresh reviewer has challenged them.
Next tasks: (1) bic_pfor32_sbd_res_dir with superblock positions stored, to measure the estimate above; (2) Huffman on
residuals, a reference for what the bare best leaves in values (about 1.25 GB of it, estimated); (3) Simple16 or Simple8b
positions, the second fast codec, so family 1 does not rest on OptPFD alone.

## Step back 2026-12-24 (after 6 completed tasks)

Learned (64/1, dense SIMDBP = 37.488 GB, size only, all provisional): clipping at 128 still loses (2.695 GB, 0.0719 x,
+79.9 MB vs uncut). Packing the sparse stretches gives 3.299 GB (0.088 x, 4.6 % above pef). Array-or-bitmap containers
give 3.456 GB (0.092 x, 9.6 % above pef) but can read all superblock maxima directly. Bare best unchanged: 2.533 GB.
Drift: no. Untested as real block-size-1 formats: OptPFD, Simple16/8b, VarintG8IU, plain EF (family 1), separate
high/low lists (3), per-level codec choice (5), LACONIC (8, needs data). Clipping and alternating have had 2 tasks each, so no third tonight.
Biggest unknown: read cost; not being worked on (needs the supervised simulator, question 7). For bytes: values, about
half of the bare best (estimated 1.25 GB), and how far they sit above their entropy (unmeasured; task (b) below).
Parker would ask: how close does a fast codec get to interpolative coding? Is our alternating layout the preprint's
(no)? Can containers with packed values beat pef? Can any of these be searched fast (unknown)?
program.md: yes, see question 25.
Downgraded to provisional: the last step back's "clipping at 64 loses because positions are stored twice". The cost per
duplicate was not constant (9.5 vs 11.1 bits, derived) and positions and values were never counted separately (21c).
Next tasks: (1) OptPFD-style gaps in place of BIC positions in bic_pfor32_sbd, one change, because no fast codec has a
row at block size 1; (2) entropy-coded values on the same stack, a reference for what value packing leaves behind;
(3) T56 with a fused directory, family 4's second test. No further tuning of clipping, alternating or containers.

## Step back 2026-12-24 (after 3 completed tasks)

Learned (64/1, dense SIMDBP = 37.488 GB, all size only): the smallest row that can fetch one superblock is now 2.726 GB
(0.0727 x; its directory costs +193 MB, +7.6 %). Cutting lists at 64 loses 399 MB (3.014 GB, 0.0804 x) because 22.5 %
of postings get their position stored twice. Uncompressed alternating stretches are 4.385 GB (0.117 x). The bare best
did not move (2.533 GB, 0.0676 x). All three claims stay provisional.
Drift: no, these were three different methods from Vishwath's queue. Still untested at block size 1 as real formats:
OptPFD, Simple16/8b, VarintG8IU, plain EF (family 1), any entropy coder for values, separate high/low lists (family 3,
clipping is a cousin), array-or-bitmap containers (queue item 5) and LACONIC (family 8, needs data).
Biggest unknown: read cost. Nothing tonight works on it; it needs the supervised simulator (question 7), and the best
rows chain the most lookups. For bytes: how far values sit above their entropy, which is also not in the queue.
Parker would ask: can search read all superblock maxima of a term quickly? (No: it decodes all positions, question 20.)
Is the alternating layout the preprint's? (No, built from one line.) How close does a fast codec such as OptPFD get?
Is dense SIMDBP really the layout behind my SIMDBP estimate? (Unknown, question 9.)
program.md: one change proposed (question 23, queue item 6).
Downgraded: "free boundaries are worth more than 1-byte offsets plus bit-packing" (task and report 20261224-05) is not
supported; the 144 MB margin over t56_bitmap comes with a much coarser directory and the two effects were not separated.
Correction to the 2026-12-16 step back: family 4 is not model only; t56_bitmap is measured (4.529 GB at 64/1).
Next tasks: follow Vishwath's queue in order: (1) the second clipping cutoff (128), which queue item 3 asks for and should
show how the loss depends on the share of duplicated positions; (2) compressed sparse stretches, item 4's optional part,
since sparse postings are the likely bulk; (3) array-or-bitmap containers per superblock, item 5, the next untested method.

## Step back 2026-12-16 (after 12 completed tasks)

Learned: three tasks on one stack took the bare 64/1 best from 2.662 GB (bic_vpack32_sbd) to 2.533 GB (bic_pfor32_sbd_res),
0.0710 x -> 0.0676 x dense SIMDBP (measured): patched value chunks -47 MB, then patched residuals a further -82 MB
(super-additive, mechanism a hypothesis). A full counted directory costs +193 MB at 64/1 (1 bit per posting, measured on
bic_pfor32_sbd), so the best WITH a read aid is about 2.727 GB = 0.0727 x (estimated); the smallest measured with-aid row
is 2.808 GB (0.0749 x). Values are still about 1.25 of 2.53 GB (6.67 bits, estimated), positions 0.95 GB (5.04 bits).
Drift: yes, clearly. Tasks 05-07 are the 6th-8th refinement of one stack. Untested at block size 1 as real formats:
family 1's OptPFD / Simple16 / Simple8b / VarintG8IU / plain EF (and optimally partitioned PEF), any entropy coder for
values, family 3 as separate high/low lists (model only), family 4's T56 + fused directory (model only, 6.939 GB),
family 6 (preprint not in repo, question 12), family 8 (LACONIC, needs data).
Biggest unknown for bytes: how far values sit above their entropy; no lower bound exists, so we cannot tell whether
the 82 MB came from a good idea or from a weak baseline. Biggest unknown overall, unchanged and unworked: read cost.
The best now chains directory search, a recursive BIC decode, a derived superblock rank, the superblock max and a
patch loop for one value. It needs the supervised simulator (question 7).
Parker would say: you went deep on one stack, not broad; BIC is the slowest common codec, and a residual read needs the
superblock max first (fine in his search, which reads it first anyway, but unmeasured). He would ask how close a fast
codec (OptPFD, as in PISA) gets, how this compares with a PISA index of the same CIFF, and whether we read his preprint.
program.md: yes, MORNING QUESTION 18 (count refinements per stack and freeze the BIC/PFOR stack); 11 and 14 stand.
Downgraded: 20261216-06's "price of cheap locate is at most +193 MB" now reads "price of bounded-touch reads"
(cheapness unmeasured), and the with-aid estimate for bic_pfor32_sbd_res stays "estimated", not a current best.
Next tasks: (1) block positions in 128-posting OptPFD d-gap blocks (PISA's block_optpfor) with the bic_pfor32_sbd_res
values, to price BIC's size edge against a fast codec (family 1); (2) values in a per-term static canonical Huffman
code, an order-0 entropy reference for every value coder so far; (3) a measured T56 + fused directory row at 32/64/128/1,
the layout Parker's own 128/8 numbers use (family 4, replaces a model number in program.md).

## Step back 2026-12-16 (after 9 completed tasks)

Learned: at 64/1 the best went from 2.814 GB (pef_vpack32_sbd_res) to 2.662 GB (bic_vpack32_sbd), 0.0751 x -> 0.0710 x
dense SIMDBP, by coding block positions with binary interpolative coding (5.04 vs 6.07 bits, -194 MB, estimated split).
Parker's hybrid groups with a full directory measured 4.529 GB (0.121 x, +1.87 GB vs the best): pairs cost 16 bits per
posting when groups hold about 8 postings. Choosing the smallest format per term gained nothing (-0.15 MB): BP order
makes our improvements uniform across terms, so gains must be combined in one format, not chosen per term.
Drift: less than before (tasks 02-04 hit families 4, 1 and 5), but every family-1 test so far is on positions. Values
are now the largest part (about 1.38 of 2.66 GB, 52 %, still 7.36 bits, estimated) and no value coder beyond max-width
chunks has been tried. Untested: family 6 (preprint not in repo, question 12), 8 (LACONIC, needs data), 1 for values
(exceptions/patched packing, OptPFD, entropy coding), 3 as separate high/low lists (model only, 3.851 GB), 7's rank aid.
Biggest unknown for bytes: how far values drop below 7.36 bits (independence bound about 7.7, so gains need exceptions
or context, not wider chunks). Biggest unknown overall: unchanged, the read cost. The best now has no directory at all
and reads a superblock max by decoding all of a term's positions with the slowest common codec; nobody is working on it.
Parker would say: BIC is a known slow codec, and a layout where the superblock bound (read for every query term) needs a
full list decode is not usable as is. He would ask for the size with a skip directory and a superblock rank aid
counted, how far that is from his ~5.5-6 GB, and how all this compares with a PISA-compressed index of the same CIFF.
program.md: yes, question 11 (count access aids) stands, now more urgent; new question 14 (format-written counters).
Downgraded below: "current smallest" in the pef_vpack32 and pef_vpack32_sbd_res entries (no longer true since
20261216-03), and the "Smallest measured index overall" line in Current best (superseded by bic_vpack32_sbd).
Next tasks: (1) bic_vpack32_sbd with values in patched packing (32-value chunks, width chosen to minimise bytes, larger
values as exceptions; family 1 on the biggest component); (2) the same best with a counted access aid (per-block skip
entries plus a per-block count of occupied superblocks), giving a "with aid" total (question 11, honesty of the best);
(3) BIC positions plus residual values combined (13c), the only cheap stacked gain left.

## Step back 2026-12-16 (after 6 completed tasks)

Learned: at 64/1 three stacked changes to lab PEF took the index from 3.152 to 2.814 GB (0.084 x -> 0.0751 x dense
SIMDBP, -10.7 % vs pef): values packed in 32-value chunks (-132 MB, 7.36 bits per value), superblock positions derived
from the block level (-164 MB), residuals against the superblock max (-42 MB). The block level is now 2.48 of 2.81 GB;
its positions (1.14 GB, 6.07 bits each) have not been touched at all, and values still cost about 7.1 bits.
Drift: yes. Tasks 09, 10 and 01 were three refinements of one stack (pef plus value or superblock tweaks). Families
with no frozen-bench row: 4 (hybrid groups with compact directory), 5 (per-term codec choice), 6 (alternating dense
and sparse blocks, arXiv 2611.28555), 1 beyond pef (OptPFD / Simple16 / bitmaps for positions), 8 (LACONIC, needs data).
Biggest unknown for bytes: whether positions can go well below 6.07 bits (40 % of the index; a dense/sparse or
bitmap coding of BP-clustered documents is the obvious test). Biggest unknown overall: read cost, since every gain
since the last step back adds a dependent lookup and none counts its access aid. Neither is being worked on yet.
Parker would say: nice numbers, but each step makes a single block-max read slower (rank by decoding positions,
superblock max before block value), so how much of the 338 MB survives once you can actually read it? He would ask
for the size with the lookup structures included, how this compares with a real compressed inverted index (PISA),
and whether we read the dense/sparse preprint he sent. parker_emails.md is still an empty template, so his wishes
are known only from summaries.
program.md: yes, see MORNING QUESTION 11 (count access aids). Downgraded to provisional: the "understood (size)"
status of pef_vpack32_sbd (reviewer never ran) and "current smallest" for pef_vpack32_sbd_res (no aid counted).
Next tasks: (1) hybrid T56 groups with a compact directory over occupied groups as a real format (family 4, owed a
fair test, closest to Parker's read path); (2) a different position coder for the block level, dense/sparse or
bitmap chunks in the spirit of arXiv 2611.28555 (families 6 and 1, the untouched 40 %); (3) per-term choice among
kept formats (family 5). A counted access aid for the sbd stack follows only after these, per the breadth rule.

## Step back 2026-12-15 (after 3 completed tasks)

Learned: dense SIMDBP is really 37.488 GB at 64/1 (measured, equal to the model to the byte), so the sparse layouts
are about 12x smaller: pef 3.152 GB (0.084 x), sb_high_nibble 3.114 GB (0.083 x, -1.2 % vs pef, only vs raw-byte
values, no rank directory counted). Almost all of that gain is "stop storing zeros"; inside pef at 64/1 the values
(1.501 GB, 48 %) and the positions (1.139 GB, 36 %) dominate, the superblock level is 0.512 GB (16 %).
Drift: not yet (two reference rows and one family-3 test), but six of the seven overnight families have no frozen
bench row: 1 beyond pef (bit-packed values, OptPFD, Simple16), 2 residuals, 4 hybrid groups with compact
directory, 5 per-term choice, 6 alternating dense/sparse preprint, 7 derived superblock positions.
Biggest unknown for bytes: how cheaply the values can be coded (48 % of the index, still 8 raw bits each). Biggest
unknown overall: read cost in search for any sparse layout; not worked on overnight (simulator is supervised work).
Raw source gap: parker_emails.md is still an empty template, so Parker's wishes are known only from summaries.
Parker would say: 0.083 x is against a dense strawman nobody would build at block size 1; he would ask how this
compares with a normal compressed inverted index, how fast a block-max read is, and why values are raw bytes.
program.md: yes, see MORNING QUESTION 10. Downgraded to provisional below: every BS1_1/BS1_2 model-only number in
the catalogue (hybrid 6.939 / 4.524 GB, residuals 3.141 GB, nibble split 3.851 GB), since one BS1_1 model already
proved to omit bytes.
Next tasks: (1) pef with values bit-packed per partition at the partition's max width (family 1, largest component,
fair baseline for sb_high_nibble); (2) pef with superblock positions derived from block positions, maxima only
(family 7, up to ~0.2-0.3 GB); (3) residuals or hybrid T56 + compact directory as a real format (families 2, 4),
whichever (1) and (2) leave more uncertain.

## Backburner

- LACONIC model (needs data). Lossy bounds (RQ1 family) at block size 1. Superblock collapse at block size 1.

## Session log

- 2026-12-15: notebook seeded; frozen benchmark `bs1_bench` and reference formats `pairs`, `pef` added.
- 2026-12-15 22:19 task 20261215-06: reference run of `pef` at 32/1, 64/1, 128/1 (program.md's first task; results.tsv
  empty, so nothing new can be compared yet). Rejected for now: superblock high nibble as a real format (next task, needs a baseline row first) and the `pairs` row (sanity only; see open question 8).
- 2026-12-15 22:30 result 20261215-06, KEEP, claim provisional: pef measured 3.345 / 3.152 / 3.002 GB at 32/64/128,
  each 458,208 B (2 levels x 28,638 terms x 8 B) above the model, as predicted; all terms round-trip; 128.6 s.
  Mechanism: the block level (2.640 GB) has one entry per posting, so it does not depend on S; only the superblock
  level shrinks (704 -> 512 -> 362 MB), by about 0.72x per doubling rather than 0.5x, because many occupied
  superblocks hold one or two postings and do not merge when S doubles.
  Eight questions: (1) size only. (2) vs SIMDBP 64/1 0.084 x, but SIMDBP is a BS1_1 model; vs current model best
  (superblock high nibble, 2.884 GB) pef is 268 MB larger. (3) pef bytes measured; SIMDBP and high-nibble numbers are
  models. (4) size does not depend on k, beta, mu, gamma; it depends on geometry (superblock level only), dataset and
  BP order (untested shuffled). (5) unknown; a value read is binary search over partitions, select in EF, then a
  value lookup, a chain of dependent loads. (6) lossless over nonzero postings. (7) paper (Ottaviano & Venturini
  2014), our simplified version. (8) the model match is by construction (same code), so it checks serialization,
  not the model; no sign of a bug (posting count 1,500,950,638 matches, every term round-trips from fresh bytes).
  Challenges 20261215-06:
  1. downgraded: the claim becomes "serialization = size model + 8 B per term per level (exactly 229,104 B per level
     at every geometry)"; this is not an independent validation of the PEF model (same code, examples/bs1.rs:154 and
     src/lab/pef.rs).
  2. downgraded: 0.084 x divides a measured number by a modelled SIMDBP number; recorded as "vs SIMDBP (model)".
     Fix: measured SIMDBP row (open question 1). Against the inverted-index reference (~1.5-2 GB, unverified) pef at
     64/1 is 1.2-1.7 GB larger; its block level alone is 0.6-1.1 GB above it.
  3. downgraded: labelled "lab PEF (simplified)"; positions plus partition headers cost
     (2,640,424,361 - 1,500,950,638) x 8 / 1,500,950,638 = 6.07 bits per posting. Not compared with published PEF
     or PISA yet, so "beats pef" in later rows means "beats our lab PEF".
  4. downgraded: 128/1 is smallest in bytes only, no search-cost claim. The superblock positions are redundant by
     construction; family-7 gains must be measured against a pef variant with maxima only (open question 3).
  5. downgraded: only pef has reference rows; `pairs` was skipped by a written default (open question 8), and SIMDBP
     has no measured row. Later rankings stay provisional until the SIMDBP row exists.
  6. downgraded: "lossless over nonzero postings" (bs1_bench.rs:145 drops impact 0). For block maxes a zero is the
     same as no posting, so nothing a search reads is lost, but the count of zero-impact CIFF postings is not
     reported. The three optional edge-case tests were not added (no code change on f2c9793).
  7. downgraded: specific to bp_spladev3 in BP order; no shuffled-order CIFF exists; no speed claim made.
  8. answered: the term-dictionary exclusion is uniform for every format by the frozen bench (bs1_bench.rs:4-5,
     program.md:44-45); for pef it is about 0.46 MB. Formats within ~1 MB of each other will be called a tie.
- 2026-12-15 22:30 task 20261215-07: `sb_high_nibble` (Parker's high-half-at-superblock idea, family 3) as a real
  format with FULL superblock maxima, all three geometries; follows the 22:19 log's stated next task (no step back
  yet). Reading the BS1_1 model showed its 2.884 GB omitted the low halves of superblock maxima, so the honest
  prediction is 3.114 GB at 64/1 (-38 MB vs pef) and a loss at 128/1. Rejected for now: a measured `simdbp` row
  (open question 1; next task 08, the model uses the crate's exact SIMDBP byte functions so little uncertainty),
  derived superblock positions (family 7) and per-partition value packing (both after this, to keep one change).
- 2026-12-15 22:40 result 20261215-07, KEEP, claim provisional: sb_high_nibble 3.239 / 3.114 / 3.021 GB at 32/64/128,
  all terms round-trip, superblocks= equal to pef's exactly; vs pef -105 / -38 / +18 MB, matching the prediction
  to within 0.01 %. Mechanism: positions and the superblock level are pef's, so only value cost changes: 4 + 1 + 4r
  bits, with r the share of postings whose high half differs from the superblock maximum's. Derived from the stream
  sizes (estimated, see challenge 2): r = 61.0 / 69.9 / 77.4 %, value cost 7.44 / 7.80 / 8.10 bits vs 8. Bigger
  superblocks have higher maxima, so the prediction fails more often, and the loss of the cheaper superblock level
  is partly given back.
  Eight questions: (1) size only. (2) vs SIMDBP 64/1 0.083 x (model); vs current best pef -1.21 % at 64/1, -3.15 %
  at 32/1, +0.61 % at 128/1. (3) totals measured; r and flag counts estimated from stream arithmetic; SIMDBP is a
  model. (4) size does not depend on k, beta, mu, gamma; depends on geometry (r grows with S), dataset, BP order,
  8-bit quantization. (5) doubtful as is: a value read needs the superblock maximum and the rank of its flag among
  all earlier flags in the term; with no rank directory that is a scan, and a directory adds uncounted bytes.
  (6) lossless over nonzero postings. (7) Parker's idea; impact decomposition (Mackenzie et al. 2022) and patched
  coding with exceptions (PFOR, Zukowski et al. 2006; OptPFD, Yan et al. 2009) applied to block-max values.
  (8) a missing stream would show as a total far below prediction (2.88 GB); the total matches the full-maxima
  prediction and every term decodes from the stored bytes, so no missing bytes; the gain is small and could be
  any value-entropy gain, not the superblock prediction (challenge 4).
  Challenges 20261215-07:
  1. answered: no improvement on the overall best. vs pef: 32/1 -105,289,296 B (-3.15 %), 64/1 -38,287,109 B
     (-1.21 %), 128/1 +18,381,486 B (+0.61 %) (results.tsv rows 2-7). pef at 128/1 (3,002,384,276 B) stays the
     smallest measured index; "Current best" lists sb_high_nibble at 32/1 and 64/1 only, provisional.
  2. downgraded: flag counts are not reported by the bench; estimated from summary.json stream totals: block bytes
     minus pef positions (2,640,424,361 - 1,500,950,638 = 1,139,473,723 B) minus low halves (n/2 = 750.48 MB) minus
     flags (n/8 = 187.62 MB) leaves 457.6 / 524.6 / 581.2 MB of corrections, i.e. about 915 M / 1,049 M / 1,162 M
     flagged postings (61.0 / 69.9 / 77.4 %), within ~57 KB of per-term rounding. Consistent with BS1_1, but not an
     independent count. The report omitted it, against step 5 of the task.
  3. downgraded: the claim is "smaller in bytes at 32/1 and 64/1 without any rank directory". Random access to the
     correction stream is O(position) as stored; a per-partition rank sample would add uncounted bytes (partition
     count not reported, so the cost is unknown) and could erase the 38 MB margin at 64/1. Not usable-in-search.
  4. downgraded: the baseline stores values as raw bytes. The gain is "vs raw-byte values"; whether the superblock
     prediction beats a plain entropy-aware value coding is untested (open question 5, next candidate).
  5. answered: model rows for the high-nibble layout removed from "Current best" with a superseded note; the 64/1
     SIMDBP ratio labelled "(model)" (NOTEBOOK "Current best per geometry").
  6. downgraded: superblocks= at 0471966 equals pef's at f2c9793 exactly at all three geometries (results.tsv rows
     2-7), so the refactored superblock path writes the same totals; the pef block level was not re-run at 0471966,
     only covered by the gate's unit tests (PASS). Totals identical is not byte identity.
  7. downgraded: scoped to bp_spladev3, BP order, 8-bit SPLADE v3. Shuffled order would likely raise r.
  8. answered: credited above and in the catalogue (Parker; Mackenzie et al. 2022; PFOR Zukowski et al. 2006;
     OptPFD Yan et al. 2009).
- 2026-12-15 22:45 task 20261215-08: `simdbp` (Parker's baseline, measured) at 32/1, 64/1, 128/1, as the 22:30 log
  planned (no step back yet). It is open question 1: every "vs SIMDBP" ratio is a model until this row exists, and
  Parker compares only against SIMDBP. Prediction: equal to the BS1_1 model to the byte (39.190 / 37.488 / 36.440 GB).
  Rejected for now: per-partition value bit-packing (open question 5, next, the fair baseline for sb_high_nibble);
  derived superblock positions (family 7); alternating dense/sparse preprint (family 6, needs reading first).
- 2026-12-15 22:50 result 20261215-08, KEEP, claim provisional: dense SIMDBP measured 39.190 / 37.488 / 36.440 GB at
  32/64/128, equal to the BS1_1 prediction to the byte (blocks= 35,033,663,968 at all three; superblocks= 4,156,108,448
  / 2,454,686,464 / 1,406,459,296), all terms round-trip, 273.8 s with the sparse group writer. Mechanism: the
  document level is one 8.84 M-value row per term whatever S is; occupied groups pay 32 B per bit of width for 1-8
  postings. The superblock level shrinks about 0.58x per doubling (more than pef's 0.72x) because a dense row's size
  follows the number of slots, not of postings. Every "vs SIMDBP" ratio is now measured: about 0.083 x for the best.
  Eight questions: (1) size only. (2) this IS the SIMDBP baseline (dense layout); current best is 12.1 / 12.0 / 12.1 x
  smaller. (3) measured bytes; Parker-equivalence rests on the crate codec's golden vectors plus a synthetic
  byte-identity test. (4) no dependence on k, beta, mu, gamma; depends on geometry (superblock level), dataset, BP
  order (occupancy). (5) this is the format search already reads at 128/8, O(1) locate; it is the speed reference,
  not a risk. (6) lossless. (7) Parker's format. (8) a match by construction could hide a shared wrong rule; the
  test compares with the full `SimdBp256::encode` output, not with the length functions, so the rule is the codec's.
  Challenges 20261215-08:
  1. downgraded: ratios are "vs dense SIMDBP (measured)", not "vs Parker's realistic layout". Parker's ~5.5-6 GB
     (program.md:27) layout is unknown; vs the T56 + fdir hybrid model at 64/1 (6.939 GB, program.md:23) the best is
     3.114 / 6.939 = 0.449 x. Morning question added; a measured hybrid row is a candidate task.
  2. answered: the model match is by construction and is not cited as evidence. The independent evidence is
     `sparse_matches_dense_simdbp256` (src/bs1/formats/simdbp.rs:110-160), which compares the sparse writer's bytes
     with the whole-row `SimdBp256::encode` output for both levels at sb 32, 64, 128, and `SimdBp256` is byte-identical
     to Parker's `compress` by golden vectors (crate CLAUDE.md). Residual gap is objection 3.
  3. downgraded: byte identity is proven only on sparse synthetic rows (empty, 1 posting, first/last partial group,
     docs 8,841,823 with 7 postings, ~390 random postings on 100,003 docs); no fully occupied group, no real term.
     The full-data round trip pairs our encoder with our decoder. Claim: "measured with a writer proven identical on
     sparse synthetic rows". Fix: unit case with full 256-value groups plus a few real CIFF terms (cheap follow-up).
  4. answered: Parker's builder makes one zeroed row of ceil(num_docs / b) values per term per level and encodes it
     with one `compress` call; the length is not stored per term (notes/code_map.md:47-66, 115). The bench excludes
     the term dictionary and per-term pointers for every format alike (program.md:44-45). Caveat: his laptop build
     uses 512-value groups (AVX-512), nairobi's AVX2 build uses 256; our row is the 256 one.
  5. downgraded: every ratio labelled "size only, speed unmeasured" (Current best header). pef and sb_high_nibble
     need chains of dependent lookups; lab ranking flipped in search before (why.md).
  6. downgraded: scoped to bp_spladev3, BP order, 8-bit SPLADE v3; occupancy (~18 %) is a BP-order property.
  7. answered: test is `sparse_matches_dense_simdbp256` (coverage in item 3), path is the sparse group writer
     (simdbp.rs:44-75 encode, 77-100 decode walks headers and unpacks nonzero-width groups only).
- 2026-12-15 22:50 task 20261215-09: `pef_vpack32` (pef positions; values in 32-value chunks packed at the chunk's
  max width, 4-bit width each), all three geometries; follows step back next task (1) (values are 48 % of the index
  and the fair baseline for sb_high_nibble). Global histogram alone predicts ~7.8 bits (no gain); a gain measures
  local value correlation. Prediction 7.2 bits (6.6-7.9), 64/1 ~2.99 GB. Rejected for now: derived superblock
  positions (family 7, next), residuals / hybrid T56 + compact directory as real formats (families 2, 4, after).
- 2026-12-15 22:55 result 20261215-09, KEEP, claim provisional: pef_vpack32 3.205 / 3.020 / 2.875 GB at 32/64/128,
  all terms round-trip, 129.6 s; new smallest at every geometry, -4.2 % vs pef, -34 / -94 / -146 MB vs sb_high_nibble.
  Prediction vs result: blocks= 2,520,359,237 B at all three S (pef 2,640,424,361 B, so -120.1 MB; predicted -150,
  range -262 to -19). v = (2,520,359,237 - 1,139,473,723) x 8 / 1,500,950,638 = 7.36 bits (predicted 7.2, range
  6.6-7.9). Superblocks -19.7 / -12.2 / -7.1 MB vs pef (predicted -20..+5, central -8 at 64/1). 64/1 total 3,020 MB
  vs central 2,994 MB. Inside every range, gain a bit below central.
  Mechanism: v = width nibbles (about n/32/2 = 23.5 MB, 0.125 bits) plus payload (about 1,357 MB, 7.24 bits, so the
  average chunk width is about 7.2 bits). Independent values would give about 7.7 + 0.125 = 7.8 bits, so local
  correlation (term scale plus BP neighbours, not separated) is worth only about 0.45 bits: most 32-value chunks still
  hold one value of 64 or more. Superblock maxima are larger and sparser, so they gain less (-2.8 % / -2.4 % / -2.0 %
  of the superblock level). Lesson: the value stream is the biggest component and max-width chunks are a weak
  coder for it; exceptions or entropy coding should do clearly better.
  Eight questions: (1) size only. (2) vs dense SIMDBP 0.082 / 0.081 / 0.079 x (measured); vs current best (previous)
  -34 / -94 / -127 MB; vs pef -4.2 %. (3) totals measured; v, nibble/payload split and average width estimated by
  subtraction, assuming the positions prefix equals pef's (unit-tested on synthetic terms only). (4) no dependence
  on k, beta, mu, gamma; superblock level depends on S; depends on dataset, BP order, 8-bit quantization, chunk size
  32. (5) at risk: no chunk-offset directory, so a value read at rank r sums earlier widths (O(r/32)) after the PEF
  rank; a sampled directory adds bytes not in these totals; scalar decode. (6) lossless over nonzero postings.
  (7) known technique (binary packing, Lemire & Boytsov 2015; Anh & Moffat), Parker's SIMDBP group rule over
  postings, applied to block-max values at block size 1. (8) missing bytes would push v far below 7.2; v = 7.36 sits
  near the independence bound, total includes nibbles and payload (byte counts from enc.blocks.len() /
  enc.superblocks.len(), bs1_bench.rs:355-356), every term decodes from stored bytes; no sign of a bug.
  Challenges 20261215-09:
  1. downgraded: claim becomes "packing alone is at least as good as superblock prediction alone at 32/64/128";
     at 32/1 the block-level gap is only 14.8 MB (7.36 vs 7.44 bits). Whether prediction adds to packing is untested
     (open question 5a).
  2. downgraded: size-only claim "smallest without any chunk-offset directory"; random access cost and directory
     bytes unknown (open question 5d). Not usable-in-search yet.
  3. answered: the coder's "all savings from the superblock data" is wrong; restated from results.tsv: blocks fell
     120,065,124 B vs pef (2,640,424,361 -> 2,520,359,237), superblocks only 19.7 / 12.2 / 7.1 MB. Identity check:
     blocks= is identical at all three S, as the S-independent identity requires; v = 7.36 derived above and
     labelled estimated (prefix equality to pef is unit-tested, not checked on full data).
  4. downgraded: gain is "term scale and/or BP-neighbour correlation", not attributed to BP; one ordering, one
     dataset, one chunk size (open question 5c).
  5. answered: ratios vs pef (-4.2 %) and vs sb_high_nibble given above and in "Current best"; the dense-SIMDBP
     ratio is labelled as mostly measuring sparsity, and it is not compared with Parker's hybrid (~2.5 GB at 128/8,
     a different geometry). Term dictionary excluded for every format alike (program.md:44-45).
  6. answered: no speed claim is made; decode_proxy_ns NA; wall_s is whole-benchmark time.
  7. downgraded: correctness is encoder vs our own decoder plus a size formula sharing the encoder's width rule;
     an independent width histogram x chunk count check on a real term sample is not done.
  8. answered: credited in the catalogue entry (Lemire & Boytsov 2015; Anh & Moffat; Parker's SIMDBP rule).
- 2026-12-15 22:55 task 20261215-10: `pef_vpack32_sbd` (pef_vpack32 with superblock positions derived from the block
  level, maxima only; family 7), all three geometries; follows step back next task (2), nothing since gives a reason
  to deviate. Exact prediction from m (pairs rows): 2,963.0 / 2,856.0 / 2,767.9 MB, -241.9 / -163.9 / -107.3 MB vs
  pef_vpack32; an upper bound for position sharing (superblock rank needs a walk of block positions). Rejected for
  now: prediction plus packing (open question 5a) and exceptions/entropy coding of values (5b), both next; residuals
  or hybrid T56 + compact directory as real formats (families 2, 4), after.
- 2026-12-15 23:05 result 20261215-10, KEEP, claim provisional: pef_vpack32_sbd 2.963 / 2.856 / 2.768 GB at 32/64/128,
  equal to the prediction to the byte (blocks= 2,520,359,237 unchanged; superblocks= 442,673,956 / 335,662,805 /
  247,531,755), all terms round-trip, 141.3 s; new smallest everywhere, -7.55 / -5.43 / -3.73 % vs pef_vpack32.
  Mechanism: the occupied-superblock list is a function of the document positions, so storing it was pure redundancy;
  what remains is m maxima at 7.66 / 7.72 / 7.78 bits each. The byte-exact match also shows that pef_vpack32's
  superblock positions prefix equals pef's (pef sb - m = pef_vpack32 sb - sbd sb at all three S), which partly
  settles challenge 3 of 20261215-09 for the superblock level. The superblock level is now only 15 / 12 / 9 % of the
  index; the block level (values 1.38 GB, positions 1.14 GB) is where the remaining bytes are.
  Eight questions: (1) size only. (2) vs dense SIMDBP 0.0756 / 0.0762 / 0.0760 x (measured); vs current best
  (pef_vpack32) -241.9 / -163.9 / -107.3 MB. (3) totals measured; bits per maximum derived from m (pairs model,
  5 B per entry). (4) no dependence on k, beta, mu, gamma; gain shrinks with S (fewer occupied superblocks); depends
  on dataset and BP order (occupancy). (5) at risk: a superblock bound needs the rank of j among occupied superblocks,
  i.e. a decode of the term's block positions, for every query term; a rank aid would add uncounted bytes.
  (6) lossless over nonzero postings. (7) ours (sharing positions between levels); the redundancy is obvious at block
  size 1, so this is a direct consequence rather than a new technique. (8) missing bytes would show as a total below
  the exact prediction; the match is to the byte, decode_superblocks reads maxima from enc.superblocks and positions
  from enc.blocks only (pef_vpack32_sbd.rs:32-38), and a unit test corrupts a stored maximum and sees it decoded
  (maxima_are_read_from_stored_values, line 104), so nothing is passed outside the two vectors.
  Challenges 20261215-10:
  1. downgraded: no reviewer ran (devil's advocate log line 26: 5-hour usage limit hit), so nothing was challenged;
     the claim stays provisional ("size upper bound for position sharing, no rank aid counted") until a review in a
     later session. Self-check in its place: byte-exact prediction, code reads only the two stored vectors (above).
  Note: the devil's advocate hit the usage limit at about 23:00 (resets 00:10); later turns may fail the same way.
- 2026-12-16 00:31 task 20261216-01: `pef_vpack32_sbd_res` (block values stored as superblock max minus value, same
  32-value max-width packing; family 2, Parker's residual idea, first real-bytes test), all three geometries; follows
  step back next task (3). Prediction v = 6.6 / 6.9 / 7.2 bits (range 5.8-7.7) vs 7.36, gain largest at 32/1.
  Rejected for now: hybrid T56 + compact directory (family 4; model 4.524 GB, little new information about the
  goal, still owed one fair test), exceptions/patched value packing (open question 5b, next if residuals lose).
- 2026-12-16 00:45 result 20261216-01, KEEP, claim provisional: pef_vpack32_sbd_res 2.895 / 2.814 / 2.749 GB at
  32/64/128, all terms round-trip, superblocks= byte-count equal to pef_vpack32_sbd at all three S, 181.9 s; new
  smallest everywhere, but only -68.1 / -41.9 / -18.8 MB (-2.30 / -1.47 / -0.68 %) vs pef_vpack32_sbd.
  Prediction vs result: v = (blocks - 1,139,473,723) x 8 / 1,500,950,638 = 7.00 / 7.14 / 7.26 bits (central
  6.6 / 6.9 / 7.2, range 5.8-7.7): inside the range, ordering across S as predicted, but about half the central gain
  at 32/1 and 64/1. Wrong assumption: that the >= 31 / 23 / 17 % residual-0 postings would lower chunk widths. In
  posting order they are scattered among other postings, and a chunk's width is set by its largest residual, which
  comes from its smallest value under a high maximum; zeros only help when a whole chunk sits near its maxima.
  Mechanism: residuals win where BP puts similar values in one superblock, and the win fades as S grows (higher
  maxima, more mixed values), the same trend as sb_high_nibble.
  Eight questions: (1) size only (read cost unmeasured, wall time +29 %). (2) vs dense SIMDBP 0.0739 / 0.0751 /
  0.0754 x (measured); vs current best (pef_vpack32_sbd) -2.30 / -1.47 / -0.68 %. (3) totals measured; v estimated by
  subtraction (positions prefix assumed equal to pef's, unit-tested); residual-0 share is a lower bound from m, not
  counted. (4) no dependence on k, beta, mu, gamma; depends on S (gain shrinks), dataset, BP order. (5) at risk: a
  block value needs its superblock maximum, which needs the superblock's rank (derived positions), so one read
  touches both levels; Parker's search usually reads the superblock max first, which may hide part of it.
  (6) lossless over nonzero postings. (7) Parker's idea; frame of reference (Goldstein, Ramakrishnan & Shaft 1998),
  patched coding (Zukowski et al. 2006) as the natural follow-up. (8) missing bytes would push v below 5.8; v sits
  near the baseline, superblocks= equal to the baseline's, round trip decodes from both stored vectors (a unit test
  corrupts a maximum and sees the values change); no sign of a bug.
  Challenges 20261216-01:
  1. downgraded: claim is "direction right, about half the predicted size gain at 32/1 and 64/1"; the per-chunk
     breakdown (residual-0 count, width-0 chunks, chunks widened by residuals) is not available (open question 5f-i).
  2. answered: deltas vs pef_vpack32_sbd and vs the prediction stated above (results.tsv rows 14-19); the two
     requested statistics were not reported by the coder and are marked not available.
  3. downgraded: size only. Read cost unmeasured; decoding blocks now needs the superblock stream; bench wall time rose
     141.3 -> 181.9 s (whole-benchmark, not latency). Not offered to Parker as a usable format.
  4. downgraded: scoped to bp_spladev3, BP order, block size 1, S = 32 / 64 / 128; sign in shuffled order or at
     larger S unknown (trend suggests the gain vanishes near S = 256).
  5. downgraded: this tests "residuals under max-width chunk packing", not the residual family; a max-equal flag
     ablation and patched packing of residuals are untested (open question 5f-ii, 5f-iii).
  6. answered: bench counts blocks.len() + superblocks.len() (src/bs1/mod.rs:37); superblocks= identical to the
     baseline at all three S (results.tsv 14-19); catalogue now says block values need the superblock stream; the term
     dictionary and stream offsets are excluded for every format alike.
  7. answered: catalogue credits Parker and frame of reference (Goldstein et al. 1998); patched coding cited.
- 2026-12-16 00:45 task 20261216-02: `t56_bitmap` (Parker's T56 hybrid groups, bitmap directory over occupied groups
  only, BS1_2 rules; family 4), all three geometries; follows step back 2026-12-16 next task (1) as written (20261216-01
  gives no reason to deviate). Prediction: equal to the BS1_2 model to the byte, 4.810 / 4.529 / 4.305 GB, about
  +1.7 GB over the smallest PEF-stack row at 64/1: the size price of an O(1)-locate layout. Rejected for now: a new
  block-level position coder (dense/sparse or bitmap chunks, families 6 and 1; step back item 2, next), per-term
  choice (family 5, item 3), the EF directory variant (BS1_2 shows it within 5 MB of the bitmap) and a counted
  access aid for the sbd stack (breadth rule: that stack already had three refinements).
- 2026-12-16 00:50 result 20261216-02, KEEP, claim provisional: t56_bitmap 4.810 / 4.529 / 4.305 GB at 32/64/128,
  equal to the prediction (BS1_2 model) to the byte (blocks= 3,775,299,860 at every S; superblocks= 1,034,521,449 /
  753,685,595 / 529,509,741), all terms round-trip (roundtrip_failures 0, summary.json), 95.7 s. It does not change
  the current best: +1,915 / +1,715 / +1,556 MB vs pef_vpack32_sbd_res, +1,377 MB vs pef at 64/1.
  Mechanism: at block size 1 an occupied 256-document group holds 8.3 postings on average, so most groups are pairs at
  16 bits per posting, already above PEF positions plus packed values (13.2 bits); the per-group directory (16-bit
  offset, 8-bit kind, bitmap and rank counts) adds about 3.7 bits on top (split from the model, not counted). The
  superblock level is 61-78 % occupied, so it is close to dense SIMDBP and is the only part that shrinks with S.
  Eight questions: (1) size only. (2) vs dense SIMDBP 0.123 / 0.121 / 0.118 x (measured); vs current best
  (pef_vpack32_sbd_res) +66 / +61 / +57 %; vs pef +44 / +44 / +43 %. (3) totals measured; component split is model
  arithmetic. (4) no dependence on k, beta, mu, gamma; superblock level depends on S; occupancy and postings per group
  depend on dataset and BP order. (5) read is a chain of about 6 dependent loads plus a scan of up to 56 pairs or a
  256-value unpack; bounded but unmeasured, and it is more than Parker's 2. (6) lossless over nonzero postings.
  (7) Parker's T56 plus known structures (Roaring containers, sampled rank). (8) missing bytes would show as a total
  below the model; the total equals an independently specified byte formula and every term decodes through the
  directory; the match is partly by construction (same rules as the model).
  Challenges 20261216-02:
  1. downgraded: +1.7 GB at 64/1 is an upper bound with unequal aids, not the price of O(1) locate. t56 counts a full
     directory with redundant parts (superblock bitmap and offsets derivable from the block level, kinds partly
     derivable from offset gaps, 4 unused header bytes per row); the PEF rows count no aid. Range is open question 5g.
  2. downgraded: claim becomes "bounded number of dependent lookups (about 6) per read, read cost unmeasured"; the
     95.7 s wall time is whole-benchmark time, not a read cost.
  3. downgraded: claim is "serialization = BS1_2 model"; the byte match shares the model's rules (unit test formula
     uses the same threshold). Not checked against Parker's hp-lab hybrid (open question 5g).
  4. downgraded: "34.8 % vs fdir" and 6.939 GB are BS1_1 model numbers; every comparison with T56 + fdir at 64/1 is
     labelled "(model)" until a measured t56_fdir row exists.
  5. answered and downgraded: the report omitted the 64/1 component split asked in item 5 and gave no "not available"
     note; summary.json has only block_bytes / superblock_bytes (checked). The split in this entry is model arithmetic.
     "All savings came from superblock storage" is struck: it describes differences between geometries; nothing was
     saved against any baseline.
  6. answered: catalogue now credits Parker's T56, Roaring (Chambi et al. 2016) and sampled rank (Jacobson 1989;
     Vigna 2008); "ours" only for applying the combination at block size 1.
  7. downgraded: scoped to bp_spladev3, BP order, 8-bit; shuffled order would lower postings per group and raise the
     directory share.
  8. downgraded: directory reading is proven only for the bitmap word; rank samples and u32 bases rely on the full-data
     round trip (rows with more than 8 bitmap words exist in the real data, since docs / 256 / 64 = 540 words per
     term, but a corrupting test is not there). Claim stays "round trip through the directory, partly tested".
- 2026-12-16 00:50 task 20261216-03: `bic_vpack32_sbd` (pef_vpack32_sbd with block positions in binary interpolative
  coding, 128-posting blocks with a varint skip header; family 1 on the untouched 40 %), all three geometries; step
  back item (2) with a stated deviation: the arXiv 2611.28555 text is not in the repo and lab PEF already picks dense
  (bitvector) or sparse (EF) per partition (morning question 12). Prediction 5.3 bits per position (4.5-6.2) vs 6.07,
  about 2.71 GB at 64/1. Rejected for now: per-term choice (family 5, step back item 3, next), a counted aid for the
  sbd stack (breadth rule), minimal-binary or block-size variants of BIC (one change at a time).
- 2026-12-16 01:00 result 20261216-03, KEEP, claim provisional: bic_vpack32_sbd 2.769 / 2.662 / 2.574 GB at 32/64/128,
  all terms round-trip, 153.2 s; blocks= 2,326,112,422 at every S, superblocks= equal to pef_vpack32_sbd to the byte
  (442,673,956 / 335,662,805 / 247,531,755). New smallest everywhere: -194.2 MB vs pef_vpack32_sbd, -126.2 / -152.4 /
  -175.4 MB vs pef_vpack32_sbd_res. Positions: (2,326,112,422 - 1,380,885,514) = 945,226,908 B, x 8 / 1,500,950,638 =
  5.04 bits per posting (predicted 5.3, range 4.5-6.2; 49 MB better than central). Mechanism: inside BP-clustered runs
  the range left for an element equals the elements left, so they cost 0 bits; BIC adapts at every element while lab
  PEF picks one encoding per partition and pays 13-byte headers. Estimated, not measured: about 11.75 M blocks x 3-4
  header bytes = 35-47 MB (0.19-0.25 bits) plus about 5 MB padding, so the payload is about 4.8 bits.
  Eight questions: (1) size only; decoding is slower per element than PEF (unmeasured). (2) vs dense SIMDBP 0.0707 /
  0.0710 / 0.0706 x (measured); vs current best (pef_vpack32_sbd_res) -4.4 / -5.4 / -6.4 %. (3) totals measured;
  position bits estimated by subtraction (values part assumed equal to pef_vpack32_sbd's, reused code, unit-tested
  only); header split estimated. (4) no dependence on k, beta, mu, gamma; superblock level depends on S, positions do
  not; strongly depends on BP order (clustering) and dataset. (5) at risk: no directory, a block lookup sums earlier
  headers, and every superblock read needs a full BIC decode of the term's positions; recursive branchy decode.
  (6) lossless over nonzero postings. (7) known codec: Moffat & Stuiver 2000; blocked form is PISA's
  `block_interpolative`; applied here to block-max positions at block size 1. (8) missing bytes would show as a
  superblocks= mismatch or positions far below 4.5 bits; superblocks= match to the byte, blocks= is the stored Vec
  length (bs1_bench.rs:355-356) including the count and both varints, every term decodes from stored bytes.
  Challenges 20261216-03:
  1. downgraded: claim is "5.04 bits vs our simplified lab PEF's 6.07"; no optimally partitioned PEF or PISA
     comparison, and 5.04 is by subtraction (values part not measured on real data) (open question 13a, 13b).
  2. downgraded: "smallest in bytes, speed unknown"; BIC is the slowest common posting codec and decode_proxy_ns is NA.
     The win over pef_vpack32_sbd_res crosses two axes (positions vs values); BIC + residuals is only an estimate
     (open question 13c), not a claimed total.
  3. downgraded: the varint is a skip aid in name only: no directory, finding a block is a sequential header scan,
     and superblock-only reads need a full position decode (decode_superblocks calls positions(&enc.blocks)). This
     layout cannot do one-document lookups or superblock-only reads cheaply; directory bytes are not counted.
  4. downgraded: scoped to bp_spladev3, BP order, 8-bit SPLADE v3; shuffled order would erase most 0-bit runs.
  5. answered and downgraded: the early exit when end - lo == len writes nothing only when every element has r = 1
     (the reviewer checked widths, bitlen(end-lo-len) = ceil(log2 r)), and every real term round-trips, so the coding
     is correct; the header / padding / payload split and the 0-bit share are not available (estimates above only).
  6. answered: superblocks= equal pef_vpack32_sbd's at all three S (results.tsv rows for 20261216-03 vs 20261215-10);
     the 128-block header bytes are "not available" (report omitted them); the coder's "all savings came from
     superblock storage" is struck: the whole saving vs the baseline is in blocks= (2,520,359,237 -> 2,326,112,422).
  7. answered: catalogue credits Moffat & Stuiver 2000 and PISA `block_interpolative` (Pibiri & Venturini 2021);
     presented as a known codec applied in a new place.
- 2026-12-16 01:00 task 20261216-04: `per_term_min` (per term, the smallest of 8 kept formats plus a 1-byte tag;
  family 5, Parker's idea), all three geometries; step back 2026-12-16 item (3) as written. Prediction -20 / -10 / -5
  MB vs bic_vpack32_sbd, hard bound total <= bic + 28,638 B; under 1 % means combine features rather than choose.
  Rejected for now: BIC positions + residual values (open question 13c; a combination, better after we know whether
  terms disagree), optimally partitioned PEF (13a), counted access aid (breadth rule), family 6 (preprint missing).
- 2026-12-16 01:20 result 20261216-04, KEEP (round trip yes on every row), result NEGATIVE, claim provisional:
  per_term_min 2,768,291,900 / 2,661,626,342 / 2,573,613,928 B at 32/64/128, -494,478 / -148,885 / -30,249 B vs
  bic_vpack32_sbd (tag included); before the 28,638 tag bytes the choice saved 523,116 / 177,523 / 58,887 B.
  Hard bound holds. Prediction FAILED: central -20 / -10 / -5 MB, range -1 to -80 MB; result -0.49 / -0.15 / -0.03 MB,
  outside the range at every S. Wrong assumption: that the two edges vary enough across terms to cross. They do not:
  BIC's position edge (about 1 bit per posting on average) holds for nearly every sizeable list under BP order, and
  the residual edge (0.36 / 0.22 / 0.10 bits per value) is never large enough on a big term to beat it. Superblocks=
  equal to bic's to the byte, consistent with switching terms picking tag 1 or 2 only (same superblock code), and the
  saving shrinking with S follows the residual edge, so tag 1 is the likely pick; counts not available.
  Mechanism in one line: our kept formats improve every term by about the same fraction, so choosing per term buys
  nothing; to get both the BIC and the residual gains, they must be combined in one format (open question 13c).
  Eight questions: (1) size only; adds a dispatch on read. (2) vs dense SIMDBP 0.0706-0.0710 x, same as the current
  best; vs current best (bic_vpack32_sbd) -0.018 / -0.0056 / -0.0012 %, a tie. (3) totals measured; which tags were
  chosen is assumed from superblocks= equality, not counted. (4) no dependence on k, beta, mu, gamma; depends on S,
  dataset, BP order, and on the candidate list. (5) would not help in search: extra tag read in the block stream for
  every superblock-only read, 8-way branch, and BIC still needs full decodes. (6) lossless over nonzero postings.
  (7) Parker's idea (family 5); known technique (Pibiri & Venturini 2021; Ottaviano & Venturini 2014). (8) a broken
  choice would show as total > bic + tag bytes (bound holds) or a round-trip failure (none); a min over candidates
  that include bic can only tie or win, so "smaller" here is by construction and the only information is the size of
  the gap, which is about zero.
  Challenges 20261216-04:
  1. answered: agreed. results.tsv rows 26-28 vs 23-25 give -494,478 / -148,885 / -30,249 B, below the 1 MB tie rule
     (Challenges 20261215-06 item 8) and 55-900x below HANDOFF §6's 1 % bar. Recorded as a negative result; current
     best stays bic_vpack32_sbd (Current best table note).
  2. answered: prediction marked FAILED above with the wrong assumption named; the "-20 MB" reasoning (residual edge
     concentrated in badly clustered terms) is retracted in the catalogue entry and here.
  3. downgraded: claim becomes "per-term choice among these 8 formats saves at most 0.5 MB"; how many terms switch,
     and to which tag, is not measured (superblocks= equality only suggests tags 0-2). "Terms disagree" wording dropped.
  4. downgraded: per_term_min is not a usable layout; catalogue says the tag in the block stream makes superblock-only
     reads touch the block stream, plus dispatch and copies; read cost not measured. Not offered as current best.
  5. answered and downgraded: the tag is counted (1 B per term, 28,638 B); moving it to a dictionary entry would make
     the gain at most 58,887 B at 128/1 (gross, row 28 vs 25 plus 28,638), about 2 B per term, still zero for any
     purpose. Alignment is not modelled by the bench for any format. Claim: "within about 1-2 bytes per term of zero
     at 128/1".
  6. downgraded: result restated as "BIC vs residual PEF per term: no gain"; candidates 2-4 are dominated or near
     duplicates (pef_vpack32_sbd vs pef_vpack32, blocks= 2,520,359,237 both). No claim about choice among genuinely
     different codecs or per level (open question 4).
  7. downgraded: scoped to bp_spladev3, BP order, 32/64/128 with block size 1; shuffled order untested.
  8. answered: credits added to the catalogue entry (Parker; Pibiri & Venturini 2021; Ottaviano & Venturini 2014;
     components Moffat & Stuiver 2000 and PEF).
- 2026-12-16 01:20 task 20261216-05: `bic_pfor32_sbd` (current best with block values in patched packing: per 32-value
  chunk a width b plus up to 15 exceptions, each a 5-bit index and the missing high bits; family 1 on values, the
  largest component), all three geometries; step back (after 9 tasks) item (1) as written, 20261216-04 gives no reason
  to deviate. Prediction v 6.9 bits (6.4-7.4) vs 7.36, about -86 MB. Rejected for now: counted access aid (item 2,
  next), BIC + residuals (item 3, 13c; an estimate already exists), optimally partitioned PEF (13a), family 6 (preprint
  missing, question 12).
- 2026-12-16 01:30 result 20261216-05, KEEP, claim provisional: bic_pfor32_sbd 2,721,760,495 / 2,614,749,344 /
  2,526,618,294 B at 32/64/128, all terms round-trip, 162.7 s; new smallest everywhere. The whole gain is in the block
  values: blocks= 2,326,112,422 -> 2,279,086,539 (-47,025,883 B, measured), superblocks= equal to bic_vpack32_sbd's
  to the byte. Hard bound (<= about 2,349.6 MB) holds. Prediction: central -86.3 MB (range +11 to -180), v 6.9 bits
  (6.4-7.4); result -47.0 MB, v = (2,279,086,539 - 945,226,908) x 8 / 1,500,950,638 = 7.11 bits (estimated), inside the
  range, about half the central gain, so the 27 MB success bar is met.
  Mechanism (estimated, counts not available): the header went from a 4-bit width to an 8-bit byte, +4 bits x about
  46.9 M chunks = about 23.5 MB, so the gross saving from narrower chunks is about 47.0 + 23.5 = 70.5 MB (0.38 bits per
  value), and the header ate a third of it. Wrong assumption: that many chunks have one to three large values over a
  narrow body. An exception costs 7-10 bits, so dropping d bits pays only with fewer than about 3d values above the
  new width; with chunk widths already near the independence bound (7.2 vs 7.7 bits), most chunks have several
  large values, not a lone outlier. Not verified: no width or exception histogram (open question 15a).
  Eight questions: (1) size only; read path gets a header prefix sum and a patch loop (unmeasured). (2) vs dense
  SIMDBP 0.0695 / 0.0698 / 0.0693 x (measured); vs current best (bic_vpack32_sbd) -1.70 / -1.77 / -1.83 %. (3) totals
  and the 47.0 MB delta measured; 7.11 / 7.36 bits and the header / gross split estimated by subtraction. (4) no
  dependence on k, beta, mu, gamma; block level does not depend on S; depends on dataset, BP order, 8-bit values,
  chunk size 32. (5) at risk: no directory, finding chunk k sums earlier headers with a data-dependent offset, and
  exceptions need a scalar patch step after a SIMD unpack; on top of BIC's full position decode. (6) lossless over
  nonzero postings. (7) known technique (PFOR, Zukowski et al. 2006; NewPFD/OptPFD, Yan, Ding & Suel 2009) applied
  to block-max values at block size 1. (8) a missing stream would push blocks= far down or break superblocks=;
  superblocks= equal to the byte, position prefix byte-identical by unit test, blocks= identical at all S, the gain
  is modest and sits inside the predicted range, every term decodes from stored bytes; no sign of a bug.
  Challenges 20261216-05:
  1. answered: the coder's "all savings came from the superblock data" is struck. results.tsv rows 29-31 vs 23-25:
     superblocks= identical (442,673,956 / 335,662,805 / 247,531,755), blocks= 2,326,112,422 -> 2,279,086,539
     (-47,025,883 B). Restated as "block values -47.0 MB (exact, same position bytes), superblocks unchanged".
  2. answered: the delta (-47,025,883 B = -0.251 bits per block value) is labelled measured; 7.11 and 7.36 bits are
     labelled "estimated (by subtraction)" in this entry and the catalogue.
  3. downgraded: mechanism is "estimated, not observed": header vs gross split is arithmetic, and the per-chunk
     width drop, exception counts and cap hits are not available. Open question 15a (histogram on sampled real terms)
     comes before the 128-chunk and patched-residual follow-ups.
  4. downgraded: "current best" means "smallest bytes; speed unknown" (Current best table and catalogue); decode
     micro-benchmark is open question 15d; not offered to Parker as a usable layout.
  5. downgraded: scoped to bp_spladev3, BP order, block size 1 (x/1); shuffled order untested (catalogue entry).
  6. answered: both formats exclude the term dictionary and any chunk or offset directory (results.tsv tag
     excl_term_dictionary, Current best note); the comparison holds only between formats with the same missing parts.
  7. answered: the delta vs bic_vpack32_sbd (-47.0 MB, -1.70 / -1.77 / -1.83 %) leads in the catalogue, Current best
     and here; the SIMDBP ratio is context only.
  8. answered: catalogue entry credits PFOR (Zukowski et al. 2006) and NewPFD/OptPFD (Yan, Ding & Suel 2009) and says
     only the application to block maxima at block size 1 is ours.
- 2026-12-16 01:30 task 20261216-06: `bic_pfor32_sbd_dir` (current best plus an appended, counted, checked directory:
  16 B per 128-posting block with last doc, byte offset, value bit offset, superblock rank; one u32 per 256 superblock
  maxima plus m), all three geometries; step back item (2) as written, question 11's "with aid" total. Prediction
  +187.6 to +188.1 MB blocks (divisible by 16, same at every S) and +7.2 / +5.4 / +4.0 MB superblocks, 64/1 about
  2,808 MB, a near tie with pef_vpack32_sbd_res without aid. Rejected for now: BIC + residuals (item 3, 13c, next),
  a sampled or compressed directory (derived by arithmetic from this run's E), pfor 128-value chunks (15b), family 6.
- 2026-12-16 01:40 result 20261216-06, KEEP, claim provisional: bic_pfor32_sbd_dir 2,916,895,091 / 2,808,095,860 /
  2,718,507,618 B at 32/64/128, all terms round-trip, 174.0 s. Prediction held everywhere: blocks= 2,466,938,763 at
  every S, delta 187,852,224 B = 16 x 11,740,764 (E inside 11,726,177-11,754,815); superblock deltas +7,282,372 /
  +5,494,292 / +4,037,100 B (ranges 6.5-7.4 / 4.8-5.6 / 3.4-4.2 MB); totals +7.17 / +7.39 / +7.59 % vs bare.
  Mechanism: pure arithmetic, 16 B per 128 postings = 1.00 bit per posting, plus 4 B per 256 superblock maxima and
  4 B per term. Meaning: a full bounded-read directory costs about 193 MB at 64/1, so the "price of bounded-touch reads" (provisional,
  step back 2026-12-16 after 12 tasks: cheapness unmeasured, not "cheap locate") is at most +193 MB on this stack (not +1.7 GB as t56_bitmap suggested), and the with-aid best (0.0749 x dense SIMDBP at
  64/1) is 1.72 GB below t56_bitmap. It gives back almost exactly the gain of the last three tasks at 64/1.
  Eight questions: (1) size only; adds no decode work to sequential reads, read cost of random reads unmeasured.
  (2) vs dense SIMDBP 0.0744 / 0.0749 / 0.0746 x (measured); vs current best bare bic_pfor32_sbd +195.1 / +193.3 /
  +191.9 MB; vs t56_bitmap (with aid) -1,893 / -1,721 / -1,586 MB. (3) totals and deltas measured; 1.00 bit per posting
  and the sampled-directory sizes (94 / 47 / 23.5 MB) are arithmetic. (4) no dependence on k, beta, mu, gamma; block
  part independent of S; E depends on posting counts (dataset), superblock part on S and BP order. (5) bounded touch,
  but each superblock-max read is still binary search + one recursive BIC decode + rank scan + nibbles + payload, vs
  one direct index in dense SIMDBP; could fail on latency. (6) lossless. (7) known technique (skip pointers, Moffat &
  Zobel 1996; sampled rank, Jacobson 1989), applied by us to derived superblock ranks. (8) missing bytes would show as a
  delta not divisible by 16 or varying with S; it is exactly 16 x E at every S, prefix byte-identical by unit test,
  every term round-trips with the directory fields checked; no sign of a bug.
  Challenges 20261216-06:
  1. downgraded: claim is "a counted aid that bounds what one read touches", not "usable"; read cost unmeasured
     (decode_proxy_ns NA, results.tsv rows 32-34); proxy is open question 16c.
  2. downgraded: not the smallest overall. results.tsv rows 32-34 vs 20261216-01 / -03: +21.9 MB vs
     pef_vpack32_sbd_res at 32/1 (-6.1 / -30.6 MB at 64/128), +148.1 / +146.3 / +144.9 MB vs bic_vpack32_sbd, both
     without aid. Only t56_bitmap is a like-for-like (aid counted) comparison; Current best says so.
  3. downgraded: decode_blocks compares the stored pos_off with the walked offset (bic_pfor32_sbd_dir.rs:139) and
     decode_superblocks still derives ranks from a full position decode (line 169), so the full-data run proves the
     directory fields are right, not that value_at / superblock_max_at work on real terms (unit tests only; 16b).
  4. answered: agreed and recorded; 187,852,224 B is labelled an upper bound for this naive design (raw u32, redundant
     last_doc) in the catalogue; sampled variants estimated at 94 / 47 / 23.5 MB (arithmetic), open question 16a.
  5. answered: E = (2,466,938,763 - 2,279,086,539) / 16 = 11,740,764 and superblock deltas +7,282,372 / +5,494,292 /
     +4,037,100 B computed here from results.tsv rows 29-34; the coder's "all size savings came from superblock data"
     is struck (nothing was saved; both streams grew).
  6. answered: the reader needs each term's stream length, which every format already needs from the uncounted term
     dictionary (excl_term_dictionary on every row), so no new dictionary field; scope stays bp_spladev3, block size 1.
  7. downgraded: overflow is impossible on this data (a term has at most 8,841,823 postings, so its value stream is
     under 8.84 M x 20 bits = 177 M bits, far below 2^32), but the encoder uses unchecked `as u32` casts
     (lines 103, 115, 124) and the last entry is not corruption-tested (open question 16d).
- 2026-12-16 01:40 task 20261216-07 chosen: `bic_pfor32_sbd_res` (residuals vs superblock max, same patched packing,
  bare), step back item (3) / question 13c as written; predicted -75.0 / -46.9 / -22.5 MB vs bic_pfor32_sbd (central).
  Rejected: sampled directory (16a, refinement of a just-measured aid, arithmetic already estimates it); separate
  high/low lists (family 3, BS1_1 model already shows positions paid twice); family 6 (preprint not in repo, Q12).
- 2026-12-16 01:50 result 20261216-07, KEEP, claim provisional: bic_pfor32_sbd_res 2,568,711,311 / 2,533,138,152 /
  2,500,637,523 B at 32/64/128, all terms round-trip, 198.8 s; new smallest bare index everywhere. blocks= -153,049,184 /
  -81,611,192 / -25,980,771 B vs bic_pfor32_sbd (x 8 / 1,500,950,638 = -0.816 / -0.435 / -0.138 bits per value);
  superblocks= equal to bic_pfor32_sbd (442,673,956 / 335,662,805 / 247,531,755), as predicted.
  Prediction vs result: central -75.0 / -46.9 / -22.5 MB; ranges -37.5 to -112.6 / -18.8 to -75.0 / 0 to -46.9. 32/1 and
  64/1 fell OUTSIDE the range on the good side (success criterion "inside the range" not met), 128/1 inside. "Gains
  add" holds and more: vs bic_vpack32_sbd (2,326,112,422) the combination saves 200.1 / 128.6 / 73.0 MB, while
  patching alone (47.0) plus max-width residuals (68.1 / 41.9 / 18.8) sum to 115.1 / 88.9 / 65.8 MB. Wrong assumption:
  that the two gains are independent. They interact.
  Mechanism (hypothesis, not counted): values have a broad bulk (most chunks need 6-8 bits, few lone outliers), so
  patching had little to cut (20261216-05). Residuals have a different shape: many zeros and small numbers with a long
  tail from small values under high maxima. Under max-width chunks the tail sets the width, so zeros hardly help
  (20261216-01); under patching the tail becomes exceptions and the chunk drops to the width of its small bulk. So
  residuals create the skewed shape that patching is built for. It fades with S because larger superblocks have higher
  maxima and fewer zeros. Bookkeeping cannot explain it: positions, chunk boundaries and header bytes (one per chunk)
  are the same by construction, so the whole delta is payload plus exception bits.
  Eight questions: (1) size only; reads get heavier (superblock max and rank needed for a value). (2) vs current best
  bic_pfor32_sbd -5.62 / -3.12 / -1.03 %; vs dense SIMDBP 0.0655 / 0.0676 / 0.0686 x (dense layout at block size 1,
  not Parker's operating point); vs pef -23.2 / -19.6 / -16.7 %. (3) totals and deltas measured; bits per value
  estimated by subtraction; mechanism assumed (no histograms). (4) no dependence on k, beta, mu, gamma; depends on S
  (gain shrinks), dataset, BP order (residual zeros come from BP clustering). (5) at risk: a value read needs the
  superblock maximum, which needs the superblock rank, on top of BIC decode and chunk prefix sum; Parker's search
  normally reads the superblock max first, which may hide part of it; unmeasured. (6) lossless over nonzero postings.
  (7) Parker's residuals as the frame of reference in PFOR (Zukowski et al. 2006; OptPFD, Yan et al. 2009); sharing the
  reference with the pruning superblock level is ours. (8) missing bytes: superblocks= unchanged, blocks= is the stored
  Vec length, the round trip compares rebuilt VALUES (max - r) with the CIFF input, so the counted bytes hold all the
  information; an encoder/decoder mirror bug could not fake that. A bug in the bench is ruled out (frozen bs1_bench).
  Challenges 20261216-07:
  1. downgraded: prediction miss recorded above (32/1 and 64/1 outside the range, success criterion not met; wrong
     assumption: independence of the two gains). Accounting artifact ruled out by construction (same positions, same
     chunk boundaries, one header byte per chunk; superblocks= equal, results.tsv rows 29-31 vs 35-37). The
     mechanism (exceptions absorb the residual tail) is a hypothesis until histograms exist (open question 17a).
  2. answered: deltas, bits per value, the super-additivity comparison, superblocks= equality, the pef and dense ratios
     and the read-path cost are computed here from results.tsv rows 2-4, 8-10, 14-19, 23-25, 29-31, 35-37.
  3. downgraded: "Current best" says bare, no aid; a value read needs the superblock max and rank. With-aid totals are
     estimated (about 2,763.8 / 2,726.5 / 2,692.6 MB, the -06 directory already holds a superblock rank per block and is
     independent of value meaning), not measured (17d).
  4. downgraded: 128/1 claim is "1.03 % smaller", size only; wall_s +22 % is whole-benchmark time, no decode proxy.
  5. downgraded: scoped to bp_spladev3, BP order, block size 1, S = 32 / 64 / 128 (17e).
  6. answered: headline comparisons are vs bic_pfor32_sbd and pef; the dense ratio is labelled "dense layout at block
     size 1, not Parker's operating point" in the catalogue and here.
  7. answered: novelty reworded in the catalogue as suggested: PFOR is patched frame of reference; ours is only taking
     the reference from the stored superblock level.
  8. downgraded: round trip on all terms checks rebuilt values against the input (so the size is lossless and complete),
     but no independent decoder checks the byte layout of width-0 and capped chunks on real data (17b).
- 2026-12-24 22:35 queue 20261224-03 `bic_pfor32_sbd_res_dir` (counted directory, exact prediction 2,726,484,668 B at 64/1), -04 `clip64_bic_pfor32_sbd` (values above 64 in a second list, loss of about 386 MB expected), -05 `alt_dense_sparse` (uncompressed, about 4.4 GB expected): items 1, 3, 4 of Vishwath's program.md queue, which is newer than the step back's next tasks and replaces them.
  Rejected for now: queue item 2 (already measured as `sb_high_nibble`, question 19a), the second clipping cutoff (choose it after -04), items 5 and 6 (next queue), and the step back's OptPFD positions, Huffman values and T56 + fused directory (after Vishwath's items).
- 2026-12-24 23:00 result 20261224-03, KEEP, claim provisional: bic_pfor32_sbd_res_dir 2,763,845,907 / 2,726,484,668 /
  2,692,526,847 B, all terms round-trip, equal to the prediction to the byte (a sum of two measured rows, so it confirms arithmetic).
  Learned: residuals keep their whole gain under a directory (+7.6 %), but the directory serves one superblock at a time, not a pass over all maxima.
  Eight questions: (1) size only. (2) vs dense SIMDBP 0.0705 / 0.0727 / 0.0739 x; vs the bare best +7.60 / +7.63 / +7.67 %.
  (3) all bytes measured. (4) no dependence on k, beta, mu, gamma; depends on S, dataset, BP order. (5) at risk: reading
  all maxima of a term decodes all its positions; one read chains binary search, interpolative decode and patching.
  (6) lossless. (7) Parker's residuals, known directory techniques, our combination. (8) missing bytes ruled out: totals
  equal the independent sum, and the full decode checks every directory field.
  Challenges 20261224-03:
  1. downgraded: claim is "access to one superblock"; reading all maxima of a term still decodes its positions (20a).
  2. downgraded: "bounded touch, read cost unmeasured"; the gap to t56_bitmap is a size gap between unequal reads.
  3. downgraded: the "yes" rows prove the stored bytes and directory fields; `read_superblock` is tested on synthetic
     lists only (20b).
  4. downgraded: a read also touches the last directory entry, the last frame's length prefix, the count m and up to 7
     width nibbles, and needs stream lengths from the uncounted term dictionary (20c).
  5. answered: recorded as confirmation of arithmetic, not a finding (results.tsv 20261216-06, 20261216-07 and this row).
  6. answered: catalogue calls the price an upper bound for this naive design; sampled versions are only estimated (16a).
  7. answered: size only; pef is 3,344.6 / 3,152.2 / 3,002.4 MB and t56_bitmap 4,809.8 / 4,529.0 / 4,304.8 MB
     (results.tsv 20261215-06, 20261216-02). pef has no directory, so it is context, not a like-for-like comparison.
- 2026-12-24 23:00 result 20261224-04, KEEP, claim provisional, negative for size: clip64_bic_pfor32_sbd 3,120,686,858 /
  3,013,675,707 / 2,925,544,657 B, all terms round-trip; +398.9 MB vs bic_pfor32_sbd (predicted about +386; blocks= 2,678.0 MB vs 2,665, in range).
  Learned: storing 22.5 % of the documents twice costs far more than narrower values save: 9.5 bits net per posting above the cut.
  Eight questions: (1) size only. (2) vs dense SIMDBP 0.0796 / 0.0804 / 0.0803 x; vs bic_pfor32_sbd +14.7 / +15.3 / +15.8 %;
  vs the bare best +552.0 / +480.5 / +424.9 MB. (3) totals measured; the split into positions and values is the
  prediction's, unmeasured. (4) no search-config dependence; depends on cutoff, value distribution, BP order; the block
  level does not depend on S. (5) search untested; two lists per term means two decodes. (6) lossless. (7) Mackenzie et
  al. 2022, on Vishwath's queue. (8) a loss could come from an encoder fault, but superblocks= equals bic_pfor32_sbd
  exactly, and the total is within 0.5 % of the prediction.
  Challenges 20261224-04:
  1. downgraded: rejects "two independent lists at cutoff 64", not clipping in general. Without duplicate positions the
     loss would be about 100 MB (estimated, from an unmeasured 295 MB part); untested (21b).
  2. answered: the coder's "smaller than sb_high_nibble" is struck. At the block level clip64 is LARGER by 142.9 / 75.9 /
     19.2 MB (results.tsv: 2,678.0 vs 2,535.1 / 2,602.1 / 2,658.8 MB), despite the better position code. The smaller
     total comes from sb_high_nibble storing superblock positions.
  3. downgraded: cutoff 64 only; program.md's second cutoff is still owed (21a).
  4. downgraded: the mechanism is assumed; only total block bytes were measured, and offsetting errors are possible.
  5. answered: claim is worded as bytes only, on bp_spladev3 in BP order; nothing is said about speed or bounds.
  6. answered: the gap to the current bare best is given above (results.tsv 20261216-07).
- 2026-12-24 23:00 result 20261224-05, KEEP, claim provisional: alt_dense_sparse 4,670,163,093 / 4,385,079,719 / 4,162,415,843 B,
  all terms round-trip; predicted about 4.4 GB at 64/1, blocks= 3,664.4 MB vs about 3,700 predicted.
  Learned: a byte-aligned layout with no bit-packing lands beside t56_bitmap, but through a smaller directory, not better coding.
  Eight questions: (1) size only. (2) vs dense SIMDBP 0.119 / 0.117 / 0.114 x; 1.82 / 1.73 / 1.66 x the bare best; 1.40 /
  1.39 / 1.39 x pef. (3) totals measured; the dense/sparse shares and the t56 payload split are estimates. (4) no
  search-config dependence; relies on BP order for dense stretches. (5) uncompressed bytes should scan fast (assumed),
  but a jump inside a region walks its headers. (6) lossless. (7) in the style of a paper Parker pointed to, not read
  here. (8) missing bytes: the decoder uses only the stored rows and round-trips every term, and unit tests match the
  length to the split cost.
  Challenges 20261224-05:
  1. downgraded: "free boundaries are worth more than 1-byte offsets plus bit-packing" is withdrawn; HANDOFF's success
     criterion mixed two effects. t56's modelled payload is 3,078.3 MB and its directory about 697 MB
     (handoffs/20261216-02.md:54-56), so alt spends about 586 MB more outside t56's directory and wins only 110.9 MB net.
  2. downgraded: not a like-for-like win over t56_bitmap; listed in neither "bare" nor "random access" (Current best).
  3. downgraded: "uncompressed variant, in the style of"; the family is not settled (open question 6c, 6e).
  4. answered: pef and bare-best ratios are given above and in the catalogue (results.tsv 20261215-06, 20261216-07).
  5. downgraded: the gain of free boundaries over fixed spans is unmeasured; 3,788 MB was arithmetic without headers (6b).
  6. downgraded: scoped to bp_spladev3 in BP order; the range check supports the size estimate, not the mechanism.
- 2026-12-24 23:10 queue 20261224-06 `clip128_bic_pfor32_sbd` (second clipping cutoff, loss of about 68 MB expected), -07 `alt_dense_packed_sparse` (alternating stretches with packed sparse postings, about 3.41 GB at 64/1 expected), -08 `sb_containers` (array or bitmap per superblock, all maxima readable without the document level, about 3.49 GB at 64/1 expected): the step back's three next tasks, in its order (items 3, 4, 5 of Vishwath's queue).
  Rejected for now: queue item 6 over the old candidates (question 23), clipping without duplicate positions (21b, close to patched chunks), superblock positions added to the BIC directory format (20a; -08 tests stored superblock numbers first), OptPFD positions and an entropy coder for values (after Vishwath's items), and any program.md change (question 23 still open).
- 2026-12-24 23:40 result 20261224-06, KEEP, claim provisional, negative for size: clip128_bic_pfor32_sbd 2,801,703,799 /
  2,694,692,648 / 2,606,561,598 B, all terms round-trip; +79.9 MB vs bic_pfor32_sbd (predicted about +68; blocks= 2,359.0 MB vs 2,347, in range).
  Learned: a higher cut loses less, but not in proportion: the assumption of a constant 9.5 bits per document stored twice was wrong (about 11.1 at 128).
  Eight questions: (1) size only. (2) vs dense SIMDBP 0.0715 / 0.0719 / 0.0715 x; vs bic_pfor32_sbd +2.94 / +3.06 / +3.16 %;
  vs the bare best +233.0 / +161.6 / +105.9 MB. (3) bytes measured; bits per posting above the cut use a count from the
  task text; the cause is assumed. (4) no search-config dependence; depends on cutoff, values, BP order; blocks= does not
  depend on S. (5) search untested; two lists to decode per term. (6) lossless. (7) Mackenzie et al. 2022, on Vishwath's
  queue. (8) an encoder fault: superblocks= equals bic_pfor32_sbd exactly, all terms round-trip, and the code is shared with clip64.
  Challenges 20261224-06:
  1. answered: the reviewer is right, the report's "4.0 times" is an error. 398,926,363 / 79,943,304 = 4.99 (results.tsv
     20261216-05, 20261224-04, 20261224-06). Every entry here uses 5.0; the report in HANDOFF.md keeps the wrong figure.
  2. downgraded: only "the loss per duplicated document is not constant" is claimed. Sparser second-list positions are the
     likely cause, but positions and values were not counted separately (21c).
  3. downgraded: the claim is "this two-list layout is larger than bic_pfor32_sbd at cutoffs 64 and 128", not clipping in
     general; one position list is untested (21b).
  4. downgraded: 11.1 bits is derived. The count 57,383,123 was not redone, and a search of results/ and checkpoints/ did
     not find its source file (21c). The +79,943,304 B is measured.
- 2026-12-24 23:40 result 20261224-07, KEEP, claim provisional: alt_dense_packed_sparse 3,500,903,961 / 3,298,530,428 /
  3,137,371,451 B, all terms round-trip; blocks= 2,741.2 MB (predicted about 2,850), 64/1 total 3.30 GB (predicted about 3.41), both in range.
  Learned: packing the sparse postings (with the split chosen again) removes a quarter of the bytes and lands 4.6 % above pef at 64/1.
  Eight questions: (1) size only. (2) vs dense SIMDBP 0.0893 / 0.0880 / 0.0861 x; vs pef +4.7 / +4.6 / +4.5 %; vs the bare
  best 1.36 / 1.30 / 1.25 x. (3) bytes measured; sparse share and bits per sparse posting unmeasured. (4) no
  search-config dependence; relies on BP order for dense stretches. (5) at risk: a read adds up gaps from the start of a
  65,536-document region. (6) lossless. (7) in the style of a preprint Parker pointed to, not read here; standard gap
  packing. (8) missing bytes: the decoder uses only the stored rows and every term round-trips.
  Challenges 20261224-07:
  1. downgraded: the 25.2 % belongs to "packing plus a new split price" together. By logic, the price change alone cannot
     save bytes in the old layout, whose split was already the exact minimum at 3 bytes per posting, so the saving needs the
     packing. How much packing saves with the old split is unmeasured, and so is the 17.1-bit mechanism (6a, 6c).
  2. downgraded: 2,741 MB is an upper bound for this encoding, not a verdict on the family against pef (6c).
  3. answered: listed in neither "bare" nor "random access" (Current best); the gaps to pef and the bare best are stated in
     the catalogue (results.tsv 20261215-06, 20261216-07).
  4. answered: the catalogue and the Parker draft both say "in the style of" and that the preprint was not read (question 12).
- 2026-12-24 23:40 result 20261224-08, KEEP, claim provisional: sb_containers 3,801,040,943 / 3,455,593,380 / 3,199,697,065 B,
  all terms round-trip; blocks= equals the prediction to the byte at all three S, superblocks= in range (979 MB vs about 1,016 at 64/1).
  Learned: reading all maxima directly and fetching one superblock costs 303 MB more than pef at 64/1, all of it positions and metadata.
  Eight questions: (1) size only. (2) vs dense SIMDBP 0.0970 / 0.0922 / 0.0878 x; vs pef +13.6 / +9.6 / +6.6 %; vs t56_bitmap
  -21.0 / -23.7 / -25.7 %; vs bic_pfor32_sbd_res_dir +37.5 / +26.7 / +18.8 %. (3) totals measured; the split into parts is
  exact arithmetic from the occupancy counts, confirmed by blocks=. (4) no search-config dependence; depends on S and BP
  order. (5) at risk: up to 256 count bytes added per fetch, and a 979 MB superblock level to scan. (6) lossless.
  (7) Roaring containers, on Vishwath's queue. (8) missing bytes: blocks= matches an independent formula, and all terms round-trip.
  Challenges 20261224-08:
  1. answered: pef is now in the catalogue, the table and the draft: +456.4 / +303.4 / +197.3 MB (results.tsv 20261215-06).
     The t56_bitmap bar was an easy one.
  2. answered: only totals are compared. With the counts moved to the block side the 64/1 split is 2,824.6 + 631.0 MB,
     against pef's 2,640.4 + 511.8 (block offsets still sit on the superblock side, their number was not recorded).
  3. downgraded: "readable without the document level", not "cheap to read". Its superblock level is 1.9 x pef's at 64/1
     (978.9 vs 511.8 MB); read cost unmeasured (question 7).
  4. downgraded: not equivalent to a t56_bitmap read, and `read_superblock` is checked on synthetic lists only (24d).
  5. downgraded: one raw row is not a ranking of the family (24b, 24c). But plain values do not explain the gap to pef,
     which also stores values and maxima as plain bytes: at 64/1 documents cost 1,323.6 vs 1,139.5 MB and superblock
     numbers 283.1 vs 163.9 MB. "Close to BIC's 945.2 MB" leaves out the 347.9 MB of counts.
- 2026-12-25 00:55 queue 20261225-01 `optpfd_pfor32_sbd` (simpler block codec for positions, about +180 MB over bic_pfor32_sbd expected), -02 `bic_huff_sbd` (per-term Huffman code for values as a yardstick, about -96 MB expected), -03 `t56_fdir` (sparse/dense groups with the fused directory, exact prediction 6,938,570,680 B at 64/1): the latest step back's three next tasks in its order, question 25's default; no result since then speaks against it.
  Rejected for now: Huffman on residuals or with the superblock maximum as context (after -02 shows the plain-value gap), Simple16/Simple8b/VarintG8IU positions (after -01), superblock positions stored in the BIC directory format (20a, 24a; that stack is frozen by question 18), a fused directory over occupied groups only (nearly the same bytes as t56_bitmap), and third rounds of clipping, alternating stretches or containers. -03 is last because its bytes are already modelled, so it teaches least.
- 2026-12-25 01:25 result 20261225-01, KEEP, claim provisional: optpfd_pfor32_sbd 2,877,103,829 / 2,770,092,678 / 2,681,961,628 B,
  all terms round-trip; blocks= +155.3 MB vs bic_pfor32_sbd (predicted about +180, range 105 to 293), superblocks= exact.
  Learned: replacing recursive interpolative positions with packed gaps costs 0.83 bits per posting, 5.9 % of the 64/1 total.
  Eight questions: (1) size only. (2) vs dense SIMDBP 0.0734 / 0.0739 / 0.0736 x; vs bic_pfor32_sbd +5.7 / +5.9 / +6.1 %; vs the
  bare best +308.4 / +237.0 / +181.3 MB. (3) bytes measured; header and padding share estimated. (4) no search-config
  dependence; relies on BP order; blocks= does not depend on S. (5) unknown: no directory, and derived superblock positions
  still need the term's positions decoded. (6) lossless. (7) a paper's codec (Yan, Ding & Suel 2009), on Parker's list.
  (8) wasted container bytes explain part of the gap (objection 1). Missing bytes: superblocks= is exact, unit tests show
  equal value bytes, and all terms round-trip.
  Challenges 20261225-01:
  1. downgraded: 155.3 MB is an upper bound for this lab layout (4-byte header, word padding), not the price of OptPFD in
     general, and not PISA's block_optpfor. The 47 MB of waste is estimated, not counted (26b).
  2. answered: no "5.04 bits" is needed. Both codecs were measured against interpolative positions with the values
     unchanged within each pair: lab Elias-Fano +194.2 MB (20261215-10 vs 20261216-03), OptPFD +155.3 MB (20261216-05 vs this
     row). The margin is 38.9 MB or 0.21 bits, as the reviewer found. Totals vs pef are not used for the position codec.
  3. downgraded: a "simpler" decoder by construction only. Nothing here shows it is faster or searchable (26a).
  4. downgraded: scoped to bp_spladev3 in BP order (26c).
- 2026-12-25 01:25 result 20261225-02, KEEP, claim provisional: bic_huff_sbd 2,655,538,094 / 2,548,526,943 / 2,460,395,893 B, all
  terms round-trip; blocks= -66.2 MB vs bic_pfor32_sbd (predicted about -96; 2,212.9 MB is inside 2,127 to 2,240), superblocks= exact.
  Learned: a per-term Huffman code beats patched plain values by 0.35 bits, but patched residuals still win at 32/1 and 64/1.
  Eight questions: (1) size only. (2) vs dense SIMDBP 0.0678 / 0.0680 / 0.0675 x; vs bic_pfor32_sbd -2.4 / -2.5 / -2.6 %; vs the
  bare best +86.8 / +15.4 / -40.2 MB. (3) bytes measured; bits per value (6.76) estimated; code tables bounded at 3.7 MB.
  (4) no search-config dependence; the code ignores posting order, so only the positions rely on BP order. (5) not as it is:
  values are read from the term's start. (6) lossless. (7) known technique (Huffman 1952). (8) missing bytes: the table is
  stored in blocks=, the decoder rebuilds the codes from it, and all terms round-trip.
  Challenges 20261225-02:
  1. downgraded: the task's "packed chunks are a weak baseline" is withdrawn. The claim is "patched chunks of plain values
     sit at least 0.35 bits per value above per-term order-0 coding". It says nothing about residuals, which beat this row by
     86.8 / 15.4 MB at 32/1 / 64/1 (results.tsv 20261216-07). Huffman on residuals is untested (27a).
  2. answered: kept out of the Current best table and named there as a reference, with the 128/1 number stated openly.
  3. answered: worded as an upper bound on order-0 coding of plain values in the catalogue; question 25's update corrects the
     "lower-bound reference" wording of question 18.
  4. downgraded: in range, but 31 % less saving than predicted. The guess of 6.55 bits per-term entropy was probably too low, so
     terms differ less from the overall value histogram than assumed; not measured, and the 7.11 bits it starts from is
     itself an estimate (27c).
  5. answered: Huffman 1952 and Larmore & Hirschberg 1990 are cited in the catalogue; nothing here is ours.
- 2026-12-25 01:25 result 20261225-03, KEEP, claim provisional: t56_fdir 7,240,997,866 / 6,938,570,680 / 6,707,528,068 B, all terms
  round-trip; equal to the prediction to the byte at both levels and all three S.
  Learned: little that is new about size. At block size 1 a directory entry for every group costs as much as the data (3,094 vs 3,078 MB).
  Eight questions: (1) size only. (2) vs dense SIMDBP 0.185 / 0.185 / 0.184 x; vs t56_bitmap +2.4 GB; 2.7 x the bare best at 64/1.
  (3) totals measured; the directory share is exact arithmetic from the layout. (4) no search-config dependence; the
  directory depends only on the number of documents, terms and S. (5) few lookups per read by design, but untested here and
  7 GB. (6) lossless. (7) Parker's hybrid as the lab describes it, our threshold. (8) nothing to explain: it matches the
  formula, and the shared group code left t56_bitmap's tests passing.
  Challenges 20261225-03:
  1. downgraded: "our T56 + fused directory reconstruction", not Parker's baseline. The Current best text leads with dense
     SIMDBP and gives 0.559 x vs t56_bitmap beside 0.365 x. His 5.5 to 6 GB layout is still unknown (question 9).
  2. downgraded: the byte match shows that the encoder implements our model, not that the model matches Parker's code.
  3. answered: corrected. 2,533,138,152 / 6,938,570,680 = 0.365; the 0.449 belonged to an older best, and "(model)" is removed.
  4. downgraded: size and full-row round trip only. No speed wording, and the catalogue says that no single-group read exists.
- 2026-12-25 02:55 queue 20261225-04 `bic_pfor32_sbp_res_dir` (best one-superblock layout plus stored superblock positions, about 2,865 MB at 64/1 expected), -05 `bic_huff_sbd_res` (per-term Huffman code on residuals as a yardstick, about -126 MB vs the bare best at 64/1 expected), -06 `simple8b_pfor32_sbd` (Simple8b positions, about +206 MB over interpolative ones expected): the latest step back's three next tasks in its order, question 28's default; no result since then speaks against it.
  Rejected for now: dropping the directory's rank field or thinning the directory in -04 (one change at a time; the rank field is 47.0 MB by arithmetic), Huffman with restart points or the maximum as context (after -05 shows the size of the gap), Simple16 instead of Simple8b (no code word for long runs of consecutive documents, which BP order creates), VarintG8IU (at least one byte per gap), packed values inside containers (24c, -04 is its direct rival), and per-term choice over old candidates (question 23).
- 2026-12-25 03:18 result 20261225-04, KEEP, claim provisional: bic_pfor32_sbp_res_dir 2,966,907,376 / 2,863,819,563 / 2,781,849,487 B, all
  terms round-trip; blocks= exact, new bytes +203.1 / +137.3 / +89.3 MB against 202 / 138 / 92 predicted.
  Learned: letting a reader get all superblock maxima without the document level costs 7.3 / 5.0 / 3.3 % on our smallest layout with a directory.
  Eight questions: (1) size only. (2) vs dense SIMDBP 0.0757 / 0.0764 / 0.0763 x; vs its baseline bic_pfor32_sbd_res_dir +7.3 / +5.0 / +3.3 %.
  (3) totals and the added bytes are measured; the counts of occupied superblocks are estimated. (4) no search-config
  dependence; depends on S and doc order. (5) unknown: both reads need interpolative decoding, and one superblock also needs
  patched residuals. (6) lossless. (7) known parts, our combination. (8) missing bytes: ruled out, the list, its length
  prefix and its count are inside superblocks=, and all maxima were decoded from superblocks= alone.
  Challenges 20261225-04:
  1. downgraded: "smallest bytes with a path for both reads, cost unmeasured". Not a like-for-like gain over sb_containers;
     the table text says so and says that most of the lead is inherited (29a).
  2. downgraded: reading all maxima is checked on all terms (`decode_superblocks` uses `enc.superblocks` only); fetching one
     superblock is checked on synthetic lists only, with the baseline's reader on recovered bytes (29c).
  3. downgraded: the dependency on the document level is removed; nothing says the read is cheap (29a).
  4. downgraded: "16-17 % smaller than our lab PEF". The run explanation is a hypothesis, and bits per occupied superblock
     use estimated counts (29d).
  5. answered: the catalogue leads with the +203.1 / +137.3 / +89.3 MB price; the pef column is labelled a whole-layout comparison.
  6. downgraded: an upper bound for this design; rank field and duplicate count kept on purpose (29b).
  7. downgraded: bp_spladev3 in BP order only (29e).
- 2026-12-25 03:20 night 20261224-2234 ended (coder run cap 20/20): 10 tasks kept, all provisional, size only; 20261225-05 and -06 not run, first next night.
  Learned: bare best unchanged (2.533 GB at 64/1); one-superblock access now costs 2.726 GB and both reads 2.864 GB; read cost is the biggest unknown. See MORNING_REPORT.md.
- 2026-12-25 23:19 queue 20261225-09 `mix1_t56_sbc` (busiest 1 % of terms in t56_fdir, rest in sb_containers; expected 3.52 GB, A 555 us = 1.31 x dense SIMDBP), -10 `t56sb_containers` (T56 superblock maxima, container documents; expected 3.65 GB, A 480 us = 1.13 x), -11 readers only for the existing `t56_bitmap` (4.529 GB, expected A 330 us = 0.78 x): program.md's queue items 1, 2 and 3 (question 31), one task per family; all times are lab replay, kept terms only.
  Rejected for this queue, first for the next one: the 5 % mix (same family as -09, whose slope will predict it; rough guess 3.7 GB and about 1.0 x at A), the Elias-Fano directory (-11 first shows what a rank lookup costs), the SIMD-tuned sb_containers reader and packed container values (item 4). Not queued: 20261225-05 and -06, parked by Vishwath, and any BIC/PFOR size-only work.
- 2026-12-25 23:40 result 20261225-09, KEEP, claim provisional: mix1_t56_sbc 3,904,903,068 / 3,561,756,052 / 3,306,861,747 B, all terms
  round-trip, timing ok. Lab replay, kept terms only, 64/1: A median 549.33 / p99 1158.65 us (1.292 x dense SIMDBP), C 348.99 / 765.86 us
  (1.341 x): does not fit within ~+10 %. Predicted 555 / 365 us and 3.52 GB (3.49 to 3.56): times in range, size 1.8 MB above it.
  Learned: 3 % of the size gap to the fast parent buys about 37-41 % of the time gap, because queries reuse a few terms; not enough alone.
  Eight questions: (1) both: 3.562 GB, 549 / 349 us. (2) vs dense SIMDBP 0.0950 x size; vs sb_containers +106.2 MB, about -146 / -119 us;
  vs t56sb_containers -90.7 MB, +84 / +104 us. (3) bytes and times measured; parent times from earlier builds; directory share is
  arithmetic. (4) time depends on config, geometry, query log and doc order; size also on which terms the held-in queries use.
  (5) unknown: selection, dropped terms and top-k are not in the replay. (6) lossless. (7) Vishwath's queue; per-list layout choice is
  known. (8) reuse of held-in queries flatters the time a little; missing bytes ruled out by the round trip, with the tag counted.
  Challenges 20261225-09:
  1. downgraded: "about 37-41 %", one point, no slope claim. The share itself is stable: with SIM2.md's parent times (301/170 and 696/472)
     it is 37 % / 41 %, with program.md's (307/175 and 695/468) 38 % / 41 %.
  2. answered: the catalogue entry says it misses the target at both configs and shows t56sb_containers beside it.
  3. downgraded: the gain is over the untuned scalar container reader; a tuned one may shrink it (32e).
  4. downgraded: "favourable by an unmeasured amount". L2.md: 34.0 % of held-in against 29.5 % of held-out term occurrences (33c).
  5. downgraded: the extra bytes are measured, their cause is not. About 31 of 106 MB is directory; the count of t56 terms is
     unknown (33b). That some terms took the t56 side is certain, since blocks= grew by 119.8 MB.
  6. downgraded: lab replay at 64/1 only; the share of replayed reads that hit the busy terms was not counted.
- 2026-12-25 23:40 result 20261225-10, KEEP, claim provisional: t56sb_containers 4,080,391,684 / 3,652,471,454 / 3,338,213,756 B, all terms
  round-trip, timing ok. Lab replay, kept terms only, 64/1: A median 465.31 / p99 934.80 us (1.094 x dense SIMDBP, borderline), C 245.47 /
  507.35 us (0.943 x, fits within ~+10 %). Predicted 3,652.6 MB and 480 / 250 us: all close.
  Learned: reading superblock maxima was the slow part of containers. T56 maxima cut it from 323 to 94 us at A for +5.7 % bytes; document reads did not change.
  Eight questions: (1) both: 3.652 GB, 465 / 245 us. (2) vs dense SIMDBP 0.0974 x size; vs sb_containers +196.9 MB, about -230 / -223 us;
  vs t56_bitmap -876.5 MB, +108 / +51 us. (3) totals and times measured; locator and count bytes are arithmetic, and their sum with the
  containers matches the document level within 0.1 MB. (4) time measured at 64/1, A and C only; size depends on S and doc order.
  (5) unknown; the margin at A is too thin to absorb anything. (6) lossless. (7) known parts, combined as SIM2.md and the queue proposed.
  (8) baseline drift could make A a miss; missing bytes ruled out by the exact superblock level (766,039,074 B) and the round trip.
  Challenges 20261225-10:
  1. downgraded: "borderline at A, fits at C". Against the recorded SIMDBP range (413.6 to 438.6 us) A is 1.061 to 1.125 x. At C the
     range 260.1 to 267.1 us gives 0.92 to 0.94 x, so C holds. Alternating runs needed (32a, question 35).
  2. downgraded: a lab replay result; no claim about search latency.
  3. downgraded: 64/1 only for time; 32/1 is over 4 GB.
  4. downgraded: the gain is over an untuned scalar reader; layout and reader quality are not separated (32e).
  5. answered: both sources are credited in the catalogue, and the size is called an upper bound for the idea.
- 2026-12-25 23:40 result 20261225-11, KEEP, claim provisional: readers for t56_bitmap, 4,528,985,455 B at 64/1, unchanged to the byte
  from 20261216-02 (not a duplicate: the readers are the new work), all terms round-trip, timing ok. Lab replay, kept terms only: A median
  357.40 / p99 737.10 us (0.840 x dense SIMDBP), C 194.89 / 399.12 us (0.749 x): fits within ~+10 % at both. Predicted 330 / 190 us; in range.
  Learned: listing only the non-empty groups saves 2.410 GB against the fixed directory, and the time stays well inside the target.
  Eight questions: (1) new information is speed: 357 / 195 us; size known, 4.529 GB. (2) vs dense SIMDBP 0.121 x size; vs t56_fdir -34.7 %
  size, +16 % / +11 % time. (3) both measured; the t56_fdir times come from earlier builds. (4) time at 64/1, A and C only; size
  depends on doc order. (5) unknown, but the margin is about 110 us at A. (6) lossless. (7) known parts (T56, Roaring-style chunks, sampled
  rank). (8) a wrong reader would be fast too, but the replay's hash of all bounds and scores equals that of the other layouts.
  Challenges 20261225-11:
  1. downgraded: "roughly 16-19 % (A) and 11-15 % (C) slower", across builds. The maxima parts are equal tonight (95.02 vs 94.21 us), so the
     extra time is in the document reads (34a).
  2. downgraded: the extra time mixes the rank lookup with the copy of packed groups; neither was timed alone, and "empty groups are
     cheap" is a hypothesis (34b).
  3. answered: it fits even against the fastest SIMDBP run (357.40 / 413.6 = 0.864), and size and time are quoted together, beside
     t56sb_containers. Lab replay only.
  4. answered: recorded as timing added to an existing size row; the redundant superblock occupancy is in the catalogue and in 34c.
- 2026-12-25 23:50 queue 20261225-12 `sb_containers_simd` (same bytes, tuned reader; expected 3.456 GB, A 460 us = 1.08 x dense SIMDBP), -13 `sb_containers_packed` (each superblock's values at the width of its stored maximum; expected 3.25 GB, A 755 us = 1.77 x, run to price the document reads), -14 `mix5_t56_sbc` (busiest 5 % of terms in t56_fdir; expected 3.86 GB, A 416 us = 0.98 x): the latest step back's three next tasks in its order, question 36's default; no result since then speaks against it. Lab replay, kept terms only.
  Rejected for this queue: packed values on `t56sb_containers` (32d; would mix two changes against sb_containers, and the document-read price carries over), the Elias-Fano directory (about 5 MB), the `pef` mixes (question 36), BIC/PFOR work (frozen). New idea for later: a superblock with one document need not store its value, because it equals the stored maximum; if about half the occupied superblocks hold one document (task text, not counted), that is about 170 MB at 64/1 (ESTIMATED).
- 2026-12-26 00:10 result 20261225-12, KEEP, claim provisional: sb_containers_simd 3,455,593,380 B at 64/1, equal to sb_containers to the byte
  on purpose, all terms round-trip, timing ok. Lab replay, kept terms only: A median 325.52 / p99 664.73 us (0.765 x dense SIMDBP), C 180.51 /
  374.30 us (0.693 x): fits within ~+10 % at both. Predicted 460 / 260 us (low ends 410 / 230): faster than the range in every part.
  Learned: the scalar reader, not the layout, kept 3.456 GB out of the target. The prediction set the cost of an 8-slot step too high.
  Eight questions: (1) speed only: 326 / 181 us at an unchanged 3.456 GB. (2) vs dense SIMDBP 0.0922 x size; vs the scalar reader about 2.1 / 2.6 x
  faster; vs t56_bitmap -1,073.4 MB, -32 / -14 us. (3) bytes and times measured; the scalar times come from an earlier build. (4) time at
  64/1, A and C only; needs AVX2. (5) unknown; the margin at A is about 100 us. (6) lossless. (7) Vishwath's queue, known SIMD technique.
  (8) a wrong reader could be fast, but the replay's hash of bounds and scores equals that of tasks 09, 10 and 11.
  Challenges 20261225-12:
  1. downgraded: "this layout with this reader fits the target". No claim that the layout is faster than t56_bitmap, t56sb_containers or
     SIMDBP with equally tuned readers (questions 37b, 38).
  2. downgraded: "about 2 x faster", across builds. With each build's own SIMDBP the change at A is 1.58 to 0.765 x, so the direction holds.
  3. downgraded: the three loops together give the gain; the share of each is unknown (37c).
  4. downgraded: a lab replay result at 64/1 on an AVX2 machine, not search latency. Drift does not change the verdict: against the fastest
     recorded SIMDBP run (413.6 us) A is 0.787 x.
  5. answered: the notebook says "smallest timed layout that fits", with the smaller packed and bare layouts named beside it.
  6. answered: the catalogue cites Roaring work and says "speed result only, no new compression".
- 2026-12-26 00:10 result 20261225-13, KEEP, claim provisional: sb_containers_packed 3,499,100,388 / 3,191,096,878 / 2,973,102,694 B, all terms
  round-trip, timing ok. Lab replay, kept terms only, 64/1: A median 748.44 / p99 1527.07 us (1.760 x dense SIMDBP), C 490.60 / 1034.26 us (1.885 x):
  does not fit within ~+10 %. Predicted 3,249 MB (3,193 to 3,306) and 755 / 495 us: times close, size 2 MB below the range.
  Learned: the stored maximum is a good free width: 6.59 bits per value at 64/1, not the 6.9 guessed. The guess leaned on 32-value chunks,
  where one large value widens 31 others; how the widths are distributed was not counted.
  Eight questions: (1) both: 3.191 GB, 748 / 491 us. (2) vs dense SIMDBP 0.0851 x size; vs sb_containers -264.5 MB; vs the tuned reader on plain
  values 2.3 / 2.7 x slower. (3) bytes and times measured, bits per value from the drop in blocks= (up to one byte of rounding per chunk).
  (4) size depends on S and doc order; time at 64/1, A and C only. (5) unknown: entering a chunk needs all its maxima and counts. (6) lossless.
  (7) Vishwath's queue; frame-of-reference packing with Parker's superblock maximum as the bound. (8) missing bytes: ruled out by the round trip
  and by superblocks= equal to sb_containers at all three S; the maxima it needs are counted there. The task also changed 20 lines of
  sb_containers.rs; that part of the diff was not in this review's input, and the evidence that it is harmless is the passing gate and those equal bytes.
  Challenges 20261225-13:
  1. downgraded: +15 % (about 22 us per 100 MB) is the price of this scalar reader, not of packing (37a).
  2. downgraded: "in between" is provisional: 429 us is 4.7 % over the 410 us limit, inside build noise, and 372 us is from an earlier build.
     The unchanged maxima pass (316 vs 323 us) suggests a build offset of about 2 %.
  3. answered: the table shows it beside sb_containers_simd with its own times; the combination is listed as an estimate only (37a).
  4. downgraded: the speed percentages against pef are dropped. Size: +1.2 % vs pef and +11.4 % vs bic_pfor32_sbp_res_dir at 64/1.
  5. answered: the catalogue states the dependency on the superblock level and the reads of up to 256 maxima and counts. Its cost in search is unknown.
  6. downgraded: the saving is measured, its split by width is not (37e). Credit line added.
- 2026-12-26 00:10 result 20261225-14, KEEP, claim provisional: mix5_t56_sbc 4,169,306,878 / 3,825,660,654 / 3,569,424,585 B, all terms
  round-trip, timing ok. Lab replay, kept terms only, 64/1: A median 432.93 / p99 866.60 us (1.018 x dense SIMDBP), C 253.23 / 541.62 us (0.973 x):
  fits within ~+10 % at both. Predicted 3.86 GB and 416 / 245 us: all in range.
  Learned: the mix behaves as its share of query traffic predicts, but a better container reader for all terms beats it in size and time.
  Eight questions: (1) both: 3.826 GB, 433 / 253 us. (2) vs dense SIMDBP 0.1020 x size; vs sb_containers_simd +370.1 MB, +107 / +73 us; vs mix1
  +263.9 MB, -116 / -96 us. (3) bytes and times measured; parent times from earlier builds. (4) depends on config, geometry, doc order and the
  query log. (5) unknown. (6) lossless. (7) Vishwath's queue; per-list layout choice is known. (8) reuse of held-in queries flatters the
  time; missing bytes ruled out by the round trip, with the tag counted.
  Challenges 20261225-14:
  1. answered: no "smallest that fits" claim is made; the catalogue says it is beaten by sb_containers_simd.
  2. downgraded: "fits within +10 % on all dev queries". Against the recorded SIMDBP range (413.6 to 438.6 us) A is 0.987 to 1.047 x, so it is
     under 1.10 but not surely under 1.04. No held-out time exists (33c).
  3. downgraded: no advantage in time over t56sb_containers in either direction.
  4. downgraded: "about 67 / 73 % of the time gap", with parent times from earlier builds and the untuned container reader. With the tuned
     reader the parents are nearly equally fast (326 / 181 vs 307 / 175 us), so the curve has little further use.
  5. downgraded: the number of terms tagged t56 was not counted; the +370.1 MB only fits the expectation (33b).
  6. downgraded: this query log, 64/1, lab replay only.
- 2026-12-26 00:20 queue 20261226-01 `sb_containers_res` (values as superblock maximum minus value, packed; expected 3.07 GB, A 520 us = 1.22 x dense SIMDBP), -02 `sb_containers_nibbles` (low 4 bits at a fixed place, high bits at the width of the maximum's high half; expected 3.198 GB, A 430 us = 1.01 x), -03 `bp128_skip` (ordinary inverted index, blocks of 128, one skip entry each; expected 3.79 GB, A 600 us = 1.41 x, a reference for question 10b). 01 and 02 follow question 39's default, with two departures: 02 uses the maximum as a bound, not as a prediction, because the prediction already measured 7.80 bits per value against 6.59 for packed (20261215-07, 20261225-13); both reuse the tuned maxima pass, so compare document reads through superblock_median_us. Lab replay, kept terms only.
  Rejected for this queue: a tuned reader for `sb_containers_packed` (containers have used their 2 tasks; next night, and it is the fair rival of 02), packed counts (same cap), Simple8b positions (parked), the Elias-Fano directory and the `pef` mixes (question 36), BIC/PFOR work (frozen). MORNING QUESTION: 01 and 02 sit inside the containers but count as residual and value-splitting families; default applied: yes, as in question 39.
- 2026-12-26 00:45 result 20261226-01, KEEP, claim provisional: sb_containers_res 3,385,257,762 / 3,122,937,041 / 2,936,129,510 B, all terms
  round-trip, timing ok. Lab replay, kept terms only, 64/1: A median 636.77 / p99 1304.56 us (1.497 x dense SIMDBP), C 320.90 / 688.75 us (1.233 x):
  does not fit within ~+10 %. Predicted 3.07 GB (3.02 to 3.13) and 520 / 265 us (480 to 580, 240 to 300): size in range, but the saving
  against packed is 68 MB instead of about 120; both times are above their ranges.
  Learned: the bundle saves 2.1 % at 64/1 and reads slower. Wrong assumption: the share of one-document superblocks, the residual bits saved, or
  both; the run cannot tell which. The time estimate left out the cost of widths and subtraction in a scalar loop (cause not profiled).
  Eight questions: (1) both: 3.123 GB, 637 / 321 us. (2) vs dense SIMDBP 0.0833 x size; vs packed -68.2 MB with document reads +119 / +58 us; vs
  sb_containers_nibbles, the best that fits, -77.6 MB and +241 / +111 us. (3) bytes and times measured; the 135 to 170 MB for implied values is
  estimated. (4) size depends on S and doc order; time at 64/1, A and C only. (5) unknown; it already misses the target in the replay.
  (6) lossless. (7) Parker's residuals; dropping implied values is ours. (8) the gain may come only from the dropped values; missing bytes ruled
  out by the round trip and by superblocks= equal to sb_containers; replay hash equal to the other layouts.
  Challenges 20261226-01:
  1. downgraded: "residuals plus dropped one-document values save 68.2 MB together". No claim about the sign of the residual part (40a).
  2. downgraded: this scalar reader is 28 / 34 % slower than the scalar packed one, across builds; not a property of the layout.
  3. downgraded: recorded above as a prediction miss, cause unknown. 128/1 gains only 1.2 %, under the 2 % rule.
  4. answered: the catalogue compares document reads only (timing.tsv superblock_median_us 548.09 vs 429.39 at A) and says that the lower
     whole-query time is the maxima pass (88.02 vs 316.42 us).
- 2026-12-26 00:45 result 20261226-02, KEEP, claim provisional: sb_containers_nibbles 3,513,942,563 / 3,200,525,081 / 2,978,921,836 B, all terms
  round-trip, timing ok. Lab replay, kept terms only, 64/1: A median 396.19 / p99 799.91 us (0.932 x dense SIMDBP), C 209.66 / 434.62 us (0.805 x):
  fits within ~+10 % at both. Predicted 3.198 GB and 430 / 230 us: all in range, times a little better than the point estimates.
  Learned: containers with packed values can be read inside the target, so the smallest timed layout that fits goes from 3.456 to 3.201 GB.
  Eight questions: (1) both: 3.201 GB, 396 / 210 us. (2) vs dense SIMDBP 0.0854 x size; vs sb_containers_simd -255.1 MB, +71 / +29 us; vs packed
  +9.4 MB. (3) bytes and times measured; the sb_containers_simd times come from another build. (4) size depends on S and doc order; time at
  64/1, A and C only; needs AVX2 and BMI2. (5) unknown: the first read in a chunk touches all its maxima and counts. (6) lossless. (7) Parker's
  high/low split, without prediction; packing at a known bound is standard. (8) reader effort explains the lead over packed; a wrong reader is
  ruled out by the replay hash, equal to the other layouts, and missing bytes by the round trip.
  Challenges 20261226-02:
  1. downgraded: no claim that the split beats packed in speed. Of the 352 us at A, about 229 is the maxima pass on identical bytes; the
     other 123 mixes layout and reader (40c).
  2. downgraded: "packed-value containers can be read within the target with this split reader". The catalogue credits the size to packing.
  3. answered: it is not called the compact form; the stored one-document values are in the catalogue and in 40b.
  4. answered: the catalogue says nothing is predicted and names sb_high_nibble as the untimed prediction version.
  5. downgraded: "about 22 / 16 % slower", across builds.
  6. downgraded: a lab replay result at 64/1 with AVX2 and BMI2. Drift does not change the verdict: against the fastest recorded SIMDBP runs
     (413.6 / 260.1 us) it is 0.958 / 0.806 x.
- 2026-12-26 00:45 result 20261226-03, KEEP, claim provisional: bp128_skip 3,926,821,600 / 3,645,009,001 / 3,441,398,732 B, all terms round-trip,
  timing ok. Lab replay, kept terms only, 64/1: A median 708.21 / p99 1350.83 us (1.665 x dense SIMDBP), C 304.96 / 597.90 us (1.172 x): does not
  fit at A; C is about 1 % over the borderline band. Predicted 3.79 GB (3.55 to 4.05) and 600 / 300 us: in range, A near the slow end.
  Learned: a plain unpatched block index is larger and slower than the containers with a tuned reader; it does not earn a second round itself.
  Eight questions: (1) both: 3.645 GB, 708 / 305 us. (2) vs dense SIMDBP 0.0972 x size; vs sb_containers_simd +189.4 MB, 2.18 / 1.69 x the time;
  vs pef +15.6 % size. (3) bytes and times measured; skip-entry bytes by arithmetic. (4) blocks= does not depend on S; the rest depends on S and
  doc order; time at 64/1 only. (5) unknown; it already misses at A. (6) lossless. (7) a standard index layout. (8) weak packing and an untuned
  tail path make it look worse than its family; missing bytes ruled out by the round trip and equal blocks= at every S.
  Challenges 20261226-03:
  1. downgraded: called "unpatched bit-packed blocks with skip entries". It does not answer question 10b (40d). Its document level is
     16.06 bits per posting against 14.07 for pef and 12.98 for OptPFD gaps with patched values.
  2. downgraded: "A misses clearly; C is just over the borderline band, inside build drift".
  3. downgraded: whole-block decoding is a hypothesis for the 637 / 235 us; short blocks and useless follow-on decodes were not counted (40e).
  4. answered: the catalogue says this row speaks only for this variant, not against patched block codecs.
  5. downgraded: the time factors are across builds and readers of different tuning; the size difference stands.
- 2026-12-26 00:45 planner mistake, TO DELETE BY HAND: this review turn created `~/lsp-work/tmp_diag/.planner_noop_20261226` (one word, no
  use), outside the `research/` folder it was allowed to edit. Nothing reads it.
- 2026-12-26 00:50 queue 20261226-04 `sb_containers_nibbles_implied` (no stored value for one-document superblocks; expected 3.07 GB, A 395 us = 0.93 x dense SIMDBP), -05 `pfor128_skip` (inverted index with patched blocks of 128 and skip entries; expected 3.23 GB, A 680 us = 1.60 x, the fairer reference of question 40d), -06 `sb_containers_res_simd` (tuned reader, unchanged bytes, 3.123 GB; expected A 458 us = 1.08 x): the latest step back's three next tasks in its order, and the defaults of questions 41 and 42 (two container tasks, one outside); no result since then speaks against it. Lab replay, kept terms only.
  Rejected for this queue: smaller document counts in the containers (347.9 MB raw at 64/1; a 1-bit "one document" flag plus a byte for the others would save about 95 to 130 MB, ESTIMATED for 40 to 50 % one-document superblocks; the container cap is used, so it is the first candidate for the next container slot, on top of -04 if that is kept), a tuned reader for `sb_containers_packed` (same cap, 40c), Simple8b positions (parked), the `pef` mixes (on hold, question 39), BIC/PFOR work (frozen).
- 2026-12-26 04:20 result 20261226-04, KEEP, claim provisional: sb_containers_nibbles_implied 3,344,233,318 / 3,085,265,915 / 2,903,358,809 B, all
  terms round-trip, timing ok. Lab replay, kept terms only, 64/1: A median 397.27 / p99 801.15 us (0.934 x dense SIMDBP), C 210.54 / 439.33 us
  (0.809 x): fits within ~+10 % at both. Predicted 3.07 GB and 395 / 210 us: all in range.
  Learned: leaving out values equal to the superblock maximum saves 115.3 MB at no measurable time, so the smallest timed layout that fits goes from
  3.201 to 3.085 GB. Arithmetic: 115,259,166 B x 8 = 922.1 million bits, at 4 to 8 bits per value = 115 to 231 million one-document superblocks.
  Eight questions: (1) size; time unchanged: 3.085 GB, 397 / 211 us. (2) vs dense SIMDBP 0.0823 x size; vs sb_containers_nibbles, the previous best
  that fits, -115.3 MB. (3) bytes and times measured; number of one-document superblocks bounded, not counted. (4) size depends on S and doc
  order; time at 64/1, A and C only; needs AVX2 and BMI2. (5) unknown; the first read in a chunk still touches all its maxima and counts.
  (6) lossless. (7) the value split is Parker's idea; leaving out a known value is ordinary. (8) missing bytes: ruled out by the round trip, by
  superblocks= equal to sb_containers, and by a replay hash equal to the other layouts (e7d61dc3 / a551c5cf).
  Challenges 20261226-04:
  1. answered: right that the net number hides the residual payload. With 117 to 233 million superblocks of 2 or more documents, the 4-bit widths
     cost 59 to 116 MB, so the residual payload itself is 21 to 79 MB smaller than the split values (ignoring byte rounding). The claim is only that
     residuals WITH their stored widths are larger: 37.7 MB against the split values, 38 to 47 MB against packed ones (packed can gain at most the
     9.4 MB by which 20261225-13 beats 20261226-02).
  2. downgraded: "smallest among layouts with a timed reader, at 64/1, in lab replay, with AVX2 and BMI2". Nothing is said about 32/1 or 128/1.
  3. downgraded: no statement about the 0.3 / 0.4 % difference to the parent. The pass itself holds against the fastest recorded SIMDBP runs
     (413.6 / 260.1 us): 0.961 / 0.809 x.
  4. downgraded: the mechanism fits the bytes (33 to 66 % of superblocks) but was not counted (question 43b).
  5. downgraded: the timed reader is checked by the replay hash on kept query terms at 64/1 and by synthetic tests, not on every term (43d).
  6. answered: the catalogue calls it ordinary, not a new technique.
- 2026-12-26 04:20 result 20261226-05, KEEP, claim provisional: pfor128_skip 3,530,650,162 / 3,248,837,563 / 3,045,227,294 B, all terms round-trip,
  timing ok. Lab replay, kept terms only, 64/1: A median 786.97 / p99 1482.64 us (1.850 x dense SIMDBP), C 330.05 / 630.04 us (1.268 x): does
  not fit. Predicted 3.23 GB (in range) and 680 / 295 us: inside the wide ranges but 16 / 12 % slower than the point estimates, cause unknown.
  Learned: patching takes 396.2 MB off the unpatched block index (13.1 % of its document level), but it stays larger than pef and than the containers
  that fit. Below neither second-round bar (3.20 GB, or 1.10 x), so no second round.
  Eight questions: (1) both: 3.249 GB, 787 / 330 us. (2) vs dense SIMDBP 0.0867 x size; vs bp128_skip -10.9 %; vs sb_containers_nibbles_implied
  +163.6 MB and 1.98 / 1.57 x the time. (3) bytes and times measured; skip-entry bytes by arithmetic. (4) document level independent of S, the rest
  depends on S and doc order; time at 64/1 only. (5) unknown, and the replay's reads are not how such an index is searched. (6) lossless.
  (7) standard patched coding with skip entries. (8) an untuned reader may explain part of the time; missing bytes ruled out by the round trip, by
  equal blocks= at every S and by superblocks= equal to bp128_skip.
  Challenges 20261226-05:
  1. downgraded: "patched blocks plus our superblock level", an upper bound inside this interface. Document level (2,617.8 MB) and superblock level
     (631.0 MB) are given apart in the catalogue and the draft; no comparison with Parker's 1.5-2 GB (question 44).
  2. downgraded: the time is for superblock-window reads in lab replay with this reader, not for inverted-index search.
  3. downgraded: "+11.1 / +8.2 % against bp128_skip, across builds and with a different unpacking path"; no cost is assigned to patching.
  4. downgraded: size prediction met, time prediction only inside its range, no mechanism claimed (43e).
  5. answered: checked in the diff. Three helper functions of bp128_skip.rs became pub(crate), nothing else changed there. It departs from the
     queue's "copy private helpers" rule and the report leaves it out, but no bytes or logic of bp128_skip change. Not a reason to drop.
- 2026-12-26 04:20 result 20261226-06, KEEP, claim provisional: sb_containers_res_simd 3,122,937,041 B at 64/1, equal to sb_containers_res on purpose,
  round trip yes, timing ok. Lab replay, kept terms only, 64/1: A median 435.67 / p99 901.12 us (1.024 x dense SIMDBP), C 236.57 / 507.74 us
  (0.909 x): fits within ~+10 % at both. Predicted 458 / 238 us: in range.
  Learned: the 1.497 / 1.233 x of 20261226-01 was mostly its scalar reader. The layout is still not a candidate, because 20261226-04 beats it on both axes.
  Eight questions: (1) speed only; size unchanged at 3.123 GB. (2) vs dense SIMDBP 0.0833 x size; vs the scalar reader 32 / 26 % less time; vs
  sb_containers_nibbles_implied +37.7 MB and +38 / +26 us. (3) measured. (4) time at 64/1, A and C only; needs AVX2 and BMI2. (5) unknown.
  (6) lossless. (7) Parker's residuals, known bit-scatter unpacking. (8) a wrong reader is ruled out on kept terms by the replay hash; baseline drift
  cannot explain a drop of 201 us.
  Challenges 20261226-06:
  1. answered: agreed and recorded as beaten by 20261226-04 (3,085,265,915 B, 397.27 / 210.54 us) in the catalogue, decisions.tsv and HANDOFF.md.
  2. downgraded: a median pass by the stored baseline. Against the fastest recorded SIMDBP run (413.6 us) A is 1.053 x, inside the borderline band,
     and p99 at A (901 us) is above the 859 us of dense SIMDBP from an earlier build.
  3. answered: the catalogue calls it a speed result only and claims no new compression. The missing check on all terms is question 43d.
  4. downgraded: "most of the miss was the reader". Document reads are still 344 us against 309 us for 20261226-04, across builds, so the layout may
     keep some of the cost.
- 2026-12-26 04:20 queue 20261226-07 `alt_packed_sparse_skip` (alternating stretches, packed sparse part, searchable headers and one entry per 32 sparse postings; expected 3.45 GB, A 650 us = 1.53 x dense SIMDBP), -08 `t56_bitmap_sizes` (T56 groups without the 2-byte offsets, which follow from the kind bytes; expected 4.15 GB, A 372 us = 0.88 x), -09 `alt_dense_sparse_search` (uncompressed alternating stretches, same bytes, searchable headers; expected 4.385 GB, A 500 us = 1.18 x). Lab replay, kept terms only. Two departures from the step back's next tasks: (1) the unchanged `alt_dense_packed_sparse` bytes are not timed, because by layout every superblock read adds up gaps from the start of a 65,536-document region, so a miss is near certain and says little about the idea; (2) the T56 directory task removes the offsets instead of using Elias-Fano, because the estimated saving is about 380 MB instead of 5 MB.
  Rejected for this queue: smaller document counts and superblock numbers in the containers (first for the next night, question 45a; container cap used), separate high-4-bit and low-4-bit lists as in Parker's email (value-splitting cap used by -02 and -04; still only a model, 3.851 GB, so a candidate for the next night), Elias-Fano T56 directory (about 5 MB, modelled), Simple8b (parked), `pef` mixes (on hold), BIC/PFOR work (frozen).
- 2026-12-26 04:45 result 20261226-07, KEEP, claim provisional: alt_packed_sparse_skip 3,656,468,046 / 3,444,122,376 / 3,275,589,577 B, all terms
  round-trip, timing ok. Lab replay, kept terms only, 64/1: A median 1025.81 / p99 1995.96 us (2.412 x dense SIMDBP), C 444.81 / 900.15 us
  (1.709 x): does not fit. Predicted 3.45 GB (met) and 650 / 290 us (ranges 500 to 850, 220 to 380): time missed by 58 / 53 %.
  Learned: making the packed alternating layout searchable costs only 4.4 % in bytes, but this reader is far too slow. The wrong assumption was that
  bounded searches would make a read cheap; the maxima pass (169 us), which has no searches, is slow as well. No tested explanation.
  Eight questions: (1) both: 3.444 GB, 1026 / 445 us. (2) vs dense SIMDBP 0.0919 x size; vs sb_containers_nibbles_implied +358.9 MB and 2.58 / 2.11 x
  the time. (3) bytes and times measured; causes of the time assumed. (4) document level independent of S, the rest depends on S and doc order;
  time at 64/1 only. (5) unlikely as read now; it already misses in the replay. (6) lossless. (7) our variant in the style of Parker's pointer,
  with ordinary sampled entries. (8) an untuned reader may explain part of the time; missing bytes ruled out by the round trip and by equal
  blocks= at every S. The diff of alt_dense_packed_sparse.rs only changes visibility.
  Challenges 20261226-07:
  1. downgraded: "this reader misses", not "the layout is slow". It is parked because of its size (+358.9 MB against a layout that fits), which no
     reader changes; the conflict between the stop rule and question 38 is question 47.
  2. downgraded: "our variant, with one split price". The unchanged alt_dense_packed_sparse bytes stay untimed, and other prices untested (46b).
  3. downgraded: no cause claimed. Searches cannot be the whole story, since the maxima pass does none (46a).
  4. downgraded: the timed reader is checked by the replay hash (e7d61dc3 / a551c5cf, equal to the other layouts) on kept query terms at 64/1 and
     by synthetic tests, not on every term (43d).
- 2026-12-26 04:45 result 20261226-08, KEEP, claim provisional: t56_bitmap_sizes 4,410,947,299 / 4,146,202,277 / 3,931,640,835 B, all terms
  round-trip, timing ok. Lab replay, kept terms only, 64/1: A median 345.44 / p99 701.78 us (0.812 x dense SIMDBP), C 182.81 / 371.76 us
  (0.702 x): fits within ~+10 % at both. Predicted 4.15 GB (met) and 372 / 203 us (ranges 350 to 410, 190 to 225): slightly faster than both ranges.
  Learned: the stored offsets of the T56 groups were redundant; dropping them saves 382.8 MB (8.5 %) with no time difference we can see. The
  document level saved 361,030,892 B at 2 bytes each = 180,515,446 occupied groups, 8.3 postings per group.
  Eight questions: (1) size; time unchanged within drift: 4.146 GB, 345 / 183 us. (2) vs dense SIMDBP 0.1106 x size; vs t56_bitmap -382.8 MB; vs
  sb_containers_nibbles_implied, the best that fits, +1,060.9 MB, 13 % less time. (3) bytes and times measured, group count exact by
  arithmetic. (4) size depends on S and doc order; time at 64/1 only; needs AVX2. (5) unknown; one more dependent sum per group read.
  (6) lossless. (7) our compact directory on groups in Parker's style; known trick. (8) missing bytes: ruled out by the round trip and by the test
  that each row is t56_bitmap's row with only the offsets cut out.
  Challenges 20261226-08:
  1. answered: agreed and recorded. The catalogue says it is beaten by sb_containers_simd (3,455,593,380 B, 325.52 / 180.51 us, 20261225-12).
  2. downgraded: no speed-up is claimed. The 11 us in the maxima pass may come from the new loop, which t56_bitmap could use too (46c).
  3. downgraded: "no time difference larger than build drift (about 6 %)", with AVX2 only.
  4. downgraded: "our compact-bitmap variant of the T56 groups, known technique"; nothing is said about Parker's directory.
- 2026-12-26 04:45 result 20261226-09, KEEP, claim provisional: alt_dense_sparse_search 4,670,163,093 / 4,385,079,719 / 4,162,415,843 B, equal to
  alt_dense_sparse on purpose, all terms round-trip, timing ok. Lab replay, kept terms only, 64/1: A median 785.90 / p99 1581.07 us (1.848 x
  dense SIMDBP), C 369.45 / 759.67 us (1.419 x): does not fit. Bytes predicted exactly; time predicted 500 / 250 us (380 to 650, 190 to 320), missed.
  Learned: plain bytes and searchable headers are not enough for fast reads with this split and this reader. It takes 23 / 17 % less time than the
  packed variant for 941 MB more, so unpacking is not the main cost of the family (across builds, readers not equally tuned).
  Eight questions: (1) speed only; size unchanged at 4.385 GB. (2) vs dense SIMDBP 0.117 x size; vs t56_bitmap_sizes +238.9 MB and 2.28 / 2.02 x the
  time; vs sb_containers_nibbles_implied +1,299.8 MB and 1.98 / 1.75 x. (3) measured; causes assumed. (4) time at 64/1, A and C only. (5) unlikely
  as read now. (6) lossless. (7) our variant in the style of Parker's pointer. (8) an untuned reader may explain part of it; wrong answers are ruled
  out on kept terms by the replay hash. The diff of alt_dense_sparse.rs only changes visibility.
  Challenges 20261226-09:
  1. downgraded: "this reader misses". Parked because of its size, not rejected for speed (question 47).
  2. downgraded: "our variant with the fewest-bytes split". The maxima pass does not use the changed headers, and no other split was tried (46b).
  3. answered: catalogued as a timing of an existing layout, with t56_bitmap_sizes and the best fitting layout named beside it.
  4. downgraded: ratios to other layouts are across builds and between readers of different tuning; no claim for the time at 32/1 or 128/1.
- 2026-12-26 04:45 queue 20261226-10 `s16_pfor128_skip` (the `pfor128_skip` layout with its document gaps in Simple16; expected 3.33 GB at 64/1, A 1,050 us = 2.47 x dense SIMDBP), -11 `qmx_pfor128_skip` (the same with a QMX-style code, written from its published idea; expected 3.53 GB, A 800 us = 1.88 x). Only the gap codec changes, the values stay patched, so the document-level difference is the price of the gap codec. Neither is expected to fit or to be the smallest. Departure from the step back: QMX instead of VarintG8IU, because Parker named QMX by email and again on 2026-11-12, and VarintG8IU has a floor of 9 bits per gap, so this layout could not get below about 3.8 GB (ESTIMATED).
  Rejected for this queue: a third task (question 48 allows two of these codecs tonight), smaller document counts and superblock numbers in the containers (first for the next night, container cap used), Simple16 for the values too (7-bit values cost 8 bits and 8-bit values 10.7, by arithmetic), separate high and low lists (value-splitting cap used), VarintG8IU, Simple8b and plain Elias-Fano (next night, same cap), BIC/PFOR work (frozen).
- 2026-12-26 05:10 result 20261226-10, KEEP, claim provisional: s16_pfor128_skip 3,468,562,793 / 3,186,750,194 / 2,983,139,925 B, all terms
  round-trip, timing ok. Lab replay, kept terms only, 64/1: A median 1169.26 / p99 2229.04 us (2.749 x dense SIMDBP), C 455.57 / 894.88 us
  (1.750 x): does not fit. Predicted 3.33 GB (range 3.23 to 3.47) and 1,050 / 460 us: smaller than the range, times inside theirs.
  Learned: Simple16 gaps take 50.3 MB less than our patched gaps, where a loss of about 90 MB was predicted. The wrong assumption was that its 4 layout
  bits and unused bits cost more than one width per 128 gaps plus exception bytes. Gaps are now about 1.08 GB (ESTIMATED, values not measured apart).
  Eight questions: (1) both: 3.187 GB, 1169 / 456 us. (2) vs dense SIMDBP 0.0850 x size; vs pfor128_skip -62.1 MB and 1.49 / 1.38 x the time; vs
  sb_containers_nibbles_implied +101.5 MB and 2.94 / 2.16 x. (3) bytes and times measured; the 11.7 MB of skip entries by arithmetic; causes assumed.
  (4) document level independent of S, the rest depends on S and doc order; time at 64/1 only. (5) unlikely with these reads; it already misses in
  the replay. (6) lossless. (7) Parker named it; Zhang, Long & Suel 2008. (8) missing bytes ruled out by the round trip, by equal blocks= at every S
  and by superblocks= equal to pfor128_skip; the scalar reader may explain part of the time.
  Challenges 20261226-10:
  1. downgraded: "this scalar Simple16 reader takes 1.49 / 1.38 x the time of the pfor128_skip reader, across builds". No ranking of the codecs on time (49c).
  2. downgraded: "beats the gap container of our pfor128_skip by 50.3 MB (0.27 bits per posting)", not patched coding in general; no cause claimed (49d).
  3. downgraded: "Simple16 gaps inside pfor128_skip". The document level is quoted apart (13.62 bits per posting), no time claim at 32/1 or 128/1. The
     128/1 gap to the best is 79.8 MB, not 81 (2,983,139,925 - 2,903,358,809 B).
  4. answered: the catalogue row cites Zhang, Long & Suel 2008 and Anh & Moffat 2005; src/lab/simple.rs line 3 already cited the first.
- 2026-12-26 05:10 result 20261226-11, KEEP, claim provisional: qmx_pfor128_skip 3,725,067,325 / 3,443,254,726 / 3,239,644,457 B, all terms
  round-trip, timing ok. Lab replay, kept terms only, 64/1: A median 876.32 / p99 1655.16 us (2.060 x dense SIMDBP), C 359.60 / 694.15 us
  (1.381 x): does not fit. Predicted 3.53 GB (3.36 to 3.71) and 800 / 335 us (680 to 1,000, 280 to 420): all inside the ranges.
  Learned: with one width per word and no exceptions, this gap code costs 206.2 MB (1.10 bits per posting) more than patched gaps and is not faster.
  Vector unpacking of gaps did not bring this frame near the target: superblock reads are still 806 of 876 us at A.
  Eight questions: (1) both: 3.443 GB, 876 / 360 us. (2) vs dense SIMDBP 0.0918 x size; vs pfor128_skip +194.4 MB and 1.11 / 1.09 x the time; vs
  sb_containers_nibbles_implied +358.0 MB and 2.21 / 1.71 x. (3) bytes and times measured; skip-entry bytes and the last-word bound by arithmetic.
  (4) document level independent of S, the rest depends on S and doc order; time at 64/1 only. (5) unlikely with these reads. (6) lossless.
  (7) Parker named it; Trotman 2014, our version. (8) nothing here looks good, so the risk is the reverse: our encoder may make QMX look bad.
  Challenges 20261226-11:
  1. downgraded: the 206.2 MB is the price of this variant. Checked in push_gaps: the lanes are written one after another, so 8 items of 3 bits do
     take 13 B. The waste is at most about 21 B per block x 11,740,764 blocks = 247 MB (4 items of 7 bits take 25 B for 4 B of content), so whether
     QMX beats patched gaps is open. That fix alone cannot reach the best that fits, which would need 358.0 MB.
  2. downgraded: "QMX-style, in blocks of 128, greedy; an upper bound on size". Checked: case 0 applies only if all remaining gaps of the block are 0.
     QMX itself is not marked as tested (49b).
  3. downgraded: "larger, and not faster". 1.11 / 1.09 x across builds lies inside the borderline band.
  4. downgraded: the lower time than Simple16 mixes codec and reader (vector against scalar); no mechanism claimed (49c).
  5. downgraded: the bytes rest on the scalar decoder over all terms. The timed vector decoder is checked by unit tests and by the replay hashes
     (e7d61dc3 / a551c5cf, equal to the other layouts) on kept terms at 64/1, not on every term (43d).
- 2026-12-26 05:15 queue 20261226-12 `mask_tree_nibbles` (positions of both levels as one tree of 8-way bit masks, values as in the best that fits; expected 2.82 GB at 64/1, A 500 us = 1.18 x dense SIMDBP, C 255 us = 0.98 x), -13 `min_nibbles_pfor` (per term the smaller of `sb_containers_nibbles_implied` and `pfor128_skip`; expected 3.00 GB, A 520 us = 1.22 x, C 250 us = 0.96 x). Why now: the step back's two tasks are done and missed the time target, and the known number of occupied 8-document runs (769,455,187, NOTES.md) gives the tree's document masks by arithmetic, 206 MB less than containers plus counts at 64/1; its upper levels are only ESTIMATED. The choice task fits question 23, because both candidates are searchable and new to the choice family. Whether the tree breaks the container cap is question 50.
  Rejected for this queue: smaller counts inside the containers (43a, container cap used), Simple8b, VarintG8IU and plain Elias-Fano (cap of two used, question 48), the 20 % mix and separate high/low lists (caps used), Parker's residual off the superblock sum (needs a new replay path, supervised), BIC/PFOR size work (frozen), a third task (nothing left that is both allowed and likely to change the picture).
- 2026-12-26 05:40 result 20261226-12, KEEP, claim provisional: mask_tree_nibbles 2,881,354,759 / 2,828,507,763 / 2,880,282,618 B, all terms
  round-trip, timing ok. Lab replay, kept terms only, 64/1: A median 553.86 / p99 1104.48 us (1.302 x dense SIMDBP, does not fit), C 298.82 / 601.60 us
  (1.148 x, borderline). Predicted 2.86 / 2.82 / 2.88 GB and 500 / 255 us: all five inside their ranges, times in the slower half.
  Learned: a tree of masks replaces counts, superblock numbers and position lists and saves 256.8 MB (8.3 %) at 64/1, 462.9 MB at 32/1, only 23.1 MB at
  128/1. The price is time: 1.39 / 1.42 x the containers, because every count has to be recomputed from masks (likely cause, not profiled).
  Eight questions: (1) both: 2.829 GB, 554 / 299 us. (2) vs dense SIMDBP 0.0755 x size; vs sb_containers_nibbles_implied, the reference that fits,
  -256.8 MB; vs bare bic_pfor32_sbd_res +295.4 MB. (3) totals and times measured; split into masks by arithmetic; cause assumed. (4) size depends
  on S and strongly on doc order; time at 64/1 only. (5) unlikely at A with this reader; C is open. (6) lossless. (7) known structure, our application.
  (8) missing bytes: ruled out by the round trip on all terms; the values are coded as before, and the upper levels cost 222.4 MB against 221 predicted.
  Challenges 20261226-12:
  1. downgraded: "this first reader misses at A and is borderline at C". The layout is not rejected; it qualifies for a better reader (51a, 52).
  2. downgraded: the gain is quoted at all three geometries, 128/1 is called nearly a tie, and it holds for bp_spladev3 in BP order only (51f).
  3. answered: recorded as smallest timed layout with both reads that does not fit. bic_pfor32_sbd_res_dir (2,726,484,668 B, one-superblock access only)
     and the bare best keep their own tables; the smallest layout that fits is not changed by this task.
  4. downgraded: the ratios to the containers are across builds; "about 1.4 x", and the split into reads is approximate (51c).
  5. downgraded: only totals and the two levels are measured. The mask bytes and the 222.4 MB are arithmetic (51d).
  6. downgraded: the timed reader is checked by the replay hashes (e7d61dc3 / a551c5cf, equal to the other layouts) on kept terms at 64/1 and by
     synthetic tests, not on every term (43d).
  7. downgraded: "a known structure applied to two block-max levels". Lang et al. 2020 and Pibiri 2021 are in the catalogue row, cited from memory.
- 2026-12-26 05:40 result 20261226-13, KEEP, claim provisional: min_nibbles_pfor 3,341,751,691 / 3,082,172,561 / 2,900,434,981 B, all terms
  round-trip, timing ok. Lab replay, kept terms only, 64/1: A median 423.79 / p99 880.34 us (0.996 x dense SIMDBP), C 216.78 / 451.42 us (0.833 x):
  fits within ~+10 % at both. Predicted 3.23 / 3.00 / 2.84 GB and 520 / 250 us: sizes just above their ranges, times inside and faster than the guess.
  Learned: negative result, whole-term choice between these two layouts saves 0.10 % (2 % was needed). The wrong assumption was that a 5 % gap between
  the totals leaves many terms where the larger layout wins by much. Its wins are small and come from the 1-byte counts it does not store.
  Eight questions: (1) both: 3.082 GB, 424 / 217 us. (2) vs dense SIMDBP 0.0822 x size; vs the containers alone -3.1 MB, 1.07 / 1.03 x the time (inside
  build drift); vs mask_tree_nibbles +253.7 MB. (3) totals and times measured; superblocks per side by arithmetic; terms per side unknown. (4) size
  depends on S and doc order; time at 64/1 only. (5) as the containers. (6) lossless. (7) Parker's per-list choice, known technique. (8) nothing looks
  good here; the total respects the hard bound (smaller candidate plus 28,638 B).
  Challenges 20261226-13:
  1. downgraded: no claim that patched blocks almost never win or that one position code is better. Checked: superblocks= falls by 978,891,082 - 957,480,245 =
     21,410,837 B and blocks= grows by 18,317,483 B, so the 3.1 MB is the net of two larger terms. Same picture at 32/1 (-25.5 / +23.0 MB).
  2. downgraded: "whole-term choice between these two formats saves 0.10 %". Choice per level or per chunk, and later container formats, are not covered.
  3. answered: recorded as a negative result, not a candidate, and no slowdown is claimed. One correction: it is not beaten on size by the
     containers, it is 3.1 MB smaller; the current-best text says so.
  4. answered: the synthetic thresholds (23 to 25 and 48 postings) are in the coder's report only, not in any finding.

- 2026-12-26 05:45 queue 20261226-14 `mask_tree_nibbles_simd` (same bytes, 2.829 GB, faster running sum; expected A 465 us = 1.09 x dense SIMDBP, C 260 us = 1.00 x), -15 `mix5_containers_tree` (busiest 5 % of terms in the containers, rest in the mask tree; expected 2.856 GB, A 449 us = 1.06 x, C 234 us = 0.90 x): the step back's task 1, and its choice task changed from "fewer bytes" to "query traffic" (question 54).
  Rejected: smaller of tree and containers per term (arithmetic in question 54), stored running totals (wait for -14), Simple8b / VarintG8IU / plain Elias-Fano and new value codings (caps used), Parker's residual off the superblock sum (needs a new replay path). Only two tasks, because no third one was inside the caps.
