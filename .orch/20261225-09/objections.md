OBJECTIONS 20261225-09
1. claim: The 1 % mix closes about 38 % (A) and 41 % (C) of the time gap between its parents, at 1.4 and 1.1 us per extra MB.
   objection: Both parents are older figures from another build and session, not rerun (307/175 and 695/468 in program.md; SIM2.md measured the same parents at 301/170 and 696/472). The same t56_fdir maxima code read 87 us in SIM2.md and 94.21 us tonight (20261225-10), so the harness moves by about 8 %. The direction holds, but the percentages and slope are approximate. One point also says nothing about the slope at 5 % or 20 %, which the task named as its purpose.
   would settle it: t56_fdir, sb_containers and mix1 timed in one session from one binary, interleaved; then the 5 % and 20 % points.
   severity: medium
2. claim: "Task success rule met" (A at most 598 us, size at most 3.63 GB).
   objection: This is a low bar, not the project target. The row is 1.292 x (A) and 1.341 x (C) dense SIMDBP, a clear miss against 1.10 x. t56sb_containers (same night) is only 90.7 MB larger (+2.5 %) and 84.0 us (A) and 103.5 us (C) faster. The mix should not be recorded as a useful operating point without that row beside it.
   would settle it: Lead the entry with "misses the target at A and C" and show t56sb_containers next to it.
   severity: medium
3. claim: Moving the busy terms to the fast layout buys this much time for 106.2 MB.
   objection: The slow parent's reader is the frozen, untuned scalar one (SIM2.md "Caveats": "close enough to the guide for tuning to matter"). Its maxima pass is 323 us against 87 us for t56_fdir. Part of what the mix "wins back" may be reader quality that queue item 4 (a SIMD sb_containers reader) would get with no extra bytes.
   would settle it: The same mix and its parent timed with a tuned container reader.
   severity: medium
4. claim: The result is only "slightly favourable" from using the held-in queries.
   objection: The bias was not measured. checkpoints/L2.md gives the 287 terms 34.0 % of term occurrences on held-in and 29.5 % on held-out, before the low-weight terms are dropped. Only a median over all 6,980 queries is reported, so "slightly" is assumed. The choice is also fitted to this query log and collection.
   would settle it: Medians for the held-out half alone, for the mix and both parents.
   severity: medium
5. claim: The extra size is the price of the t56 layout on 287 terms.
   objection: It is 106.2 MB against a predicted 62 MB, and the total (3.562 GB) is outside the predicted range. The report says "not investigated". By layout arithmetic the fixed directory is about 31 MB, so most of the +119.8 MB in blocks= is unexplained. The number of terms that actually took the t56 side is not reported either. Round trip cannot catch a wrong choice, because both sides decode correctly.
   would settle it: A count of tag = 1 terms (expect 287), their postings, and their bytes under both parents.
   severity: medium
6. claim: The time of 549 us stands for search cost.
   objection: It is a lab replay of kept terms only, at 64/1 only. Busy terms are common terms, which are plausibly dropped more often, so the 30-34 % share quoted in the hypothesis may not be the share of reads. It was not checked. No end-to-end or other-geometry claim follows.
   would settle it: The share of replayed reads that hit t56-side terms, and later an end-to-end run.
   severity: low

