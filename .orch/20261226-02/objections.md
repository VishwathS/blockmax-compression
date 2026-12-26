OBJECTIONS 20261226-02
1. claim: The low/high nibble split keeps packed's size and is fast enough to fit (0.932 x / 0.805 x), where packed missed (1.76 x / 1.89 x).
   objection: The comparison is unfair to packed. Nibbles got a new AVX2 + BMI2 document reader and the AVX2 maxima pass; packed had a scalar reader for both. Of the 352 us gain at A, about 228 us is the maxima pass on identical bytes (316 to 88), leaving about 123 us on document reads, which mixes layout and reader tuning. At C the split is about 229 us maxima and 52 us documents. Nothing shows the split is needed: a tuned packed reader was never written, and packed is 9.4 MB smaller.
   would settle it: A tuned packed reader (same SIMD effort, same maxima pass), timed in the same session.
   severity: high
2. claim: Smallest timed layout that fits (3.201 GB), about 255 MB under sb_containers_simd.
   objection: None of the 255 MB comes from the split. It comes from packing values at the superblock maximum's width, which packed already did with 9.4 MB fewer bytes. "Smallest that fits" also reflects which layouts got a tuned reader. It should be worded as "packed-value containers can be read within target with this split reader", not as a property of the split.
   would settle it: The same as item 1.
   severity: medium
3. claim: The 3.201 GB layout is the compact form of this design.
   objection: It stores both halves of every one-document superblock's value, although that value equals the maximum already in the superblock level. Task 01, run the same night, used this redundancy. Dropping them would save about 135 to 170 MB (estimated, share uncounted) with no new metadata, probably more than the whole res-versus-packed difference.
   would settle it: Count the singletons; run nibbles or packed with singleton values omitted.
   severity: medium
4. claim: This answers Parker's high/low idea.
   objection: The implementation predicts nothing and stores no corrections. It splits each value at bit 4 and uses the maximum only to set the high-half width (0 to 4 bits). The predicted-high-half version is the earlier sb_high_nibble (7.80 bits per value at 64/1), which was not timed here. The step back announced "high half predicted from the superblock maximum, timed", which is not what ran.
   would settle it: Label the row "nibble split with bounded width, no prediction" and leave the prediction idea's speed as untested.
   severity: medium
5. claim: 22 % (A) and 16 % (C) slower than sb_containers_simd.
   objection: These are different builds and sessions, and the dense SIMDBP denominator is a stored 425.3 / 260.3 us, not re-timed. The notebook reports about 6 % drift between builds. The "fits" verdict survives that drift; the exact ratios and percentages do not.
   would settle it: Time dense SIMDBP, sb_containers_simd and nibbles alternately in one session.
   severity: low
6. claim: Fits the time target.
   objection: This holds for a lab replay of kept terms at 64/1 only, using a fast path that needs AVX2 and BMI2. The scalar path was not timed, neither were 32/1 and 128/1, and it says nothing about search latency.
   would settle it: An end-to-end run; until then keep the label attached.
   severity: low

