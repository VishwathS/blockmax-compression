OBJECTIONS 20261225-10
1. claim: t56sb_containers meets the target at config A (1.094 x, "within +10 %: yes"), the first layout under 4 GB to do so.
   objection: This is borderline, not a pass. The limit is 467.83 us and the result is 465.31 us, 2.5 us (0.5 %) inside. The divisor is a stored constant (425.3 us), not timed in this run. src/access/answers.rs:9-11 says four runs of dense SIMDBP gave 413.6 to 425.8 us, an earlier build 438.6, and that a format within about 6 % of the target is borderline. Against those, 465.31 us is 1.125 x (fail), 1.093 x and 1.061 x. The three repeats (464.75-465.47) do not cover build or session drift.
   would settle it: Dense SIMDBP and t56sb timed alternately in one session, several separate runs and preferably two builds, with the spread of the ratio reported. Until then, "borderline at A, inside at C".
   severity: high
2. claim: The layout "fits" search within the latency budget.
   objection: The replay covers kept terms only and leaves out superblock selection, final scoring and top-k. SIM2.md says that if block-size-1 search must also read dropped terms, every time is too low. That would move both sides of a 0.5 % margin by unknown amounts. It is also 64/1 only, A and C only, one collection and one document order.
   would settle it: An end-to-end search run, or at least a statement that no pass or fail is claimed beyond the lab replay.
   severity: high
3. claim: Under 4 GB and inside the target.
   objection: This holds for size at 64/1 (3.652 GB) and 128/1 only. 32/1 is 4.080 GB, over 4 GB, and only 64/1 was timed. Any statement about "the layout" must name 64/1.
   would settle it: Say 64/1 in the claim; time the other geometries before generalising.
   severity: medium
4. claim: The T56 superblock level is what makes containers fast, for +196.9 MB over sb_containers.
   objection: The comparison is with the frozen sb_containers reader, whose maxima pass is untuned scalar code (323 us, SIM2.md). The new row uses the SIMD T56 reader (94.21 us). A tuned container reader could close part of this gap at 3.456 GB, so the 197 MB may be buying reader quality rather than layout. The 695/468 us baseline was also not rerun tonight.
   would settle it: The queued sb_containers_simd reader, timed in the same session as t56sb.
   severity: medium
5. claim: (catalogue risk) a new fast compact layout.
   objection: It is a direct combination of existing parts: T56 groups (Parker's hybrid, our reconstruction, with our 56 threshold) and Roaring-style containers (Chambi, Lemire, Kaser & Godin 2016). SIM2.md had already proposed exactly this mix (about 460 us by addition). The locators and counts (61.9 and 347.9 MB) are uncompressed, so 3.652 GB is an upper bound for the idea.
   would settle it: Credit both sources in the entry and call it a combination.
   severity: low

