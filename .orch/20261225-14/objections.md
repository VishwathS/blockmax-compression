OBJECTIONS 20261225-14
1. claim: Success criteria met; this is the smallest layout that fits clearly, under 4.0 GB.
   objection: The same night's sb_containers_simd makes it obsolete: 3.456 GB, which is 370 MB smaller, and faster at both configs (325 / 181 vs 433 / 253 us). t56sb_containers (3.652 GB) is also smaller and passes, although only just at A. The "smallest that fits" claim should be withdrawn.
   would settle it: Nothing for the claim as worded. A new mix over the SIMD containers reader would be a different experiment.
   severity: high
2. claim: 1.018 x at A and 0.973 x at C, below 1.04, so a clear pass.
   objection: The busy terms were chosen from held-in queries, and the replay includes those queries. Coverage is 69.7 % held-in vs 65.1 % held-out, and no held-out-only time exists. A is 433 us against a 1.04 line of about 442 us, only 2 % inside, less than the roughly 6 % build noise, with SIMDBP taken from a stored number. A could be borderline.
   would settle it: Medians on held-out queries only, with simdbp timed in the same session, several runs.
   severity: high
3. claim: 7.0 % faster than t56sb_containers at A, 3.2 % slower at C, for 4.7 % more bytes.
   objection: Both differences are at or near the noise level and they point in opposite directions. The two were timed in different runs. This shows no advantage.
   would settle it: Alternating repeats of both in one session.
   severity: medium
4. claim: The 5 % mix closes the gap between its parents roughly in proportion to traffic share (second point on the curve).
   objection: Neither parent was timed in this build; t56_fdir (307 / 175) and sb_containers (695 / 468) are older SIM2-era numbers. The containers parent also has a reader now known to be about 2x too slow, so the curve describes reader quality that has been superseded.
   would settle it: Time both parents, or their tuned versions, beside the mix.
   severity: medium
5. claim: The 1,432 busiest terms are stored as t56_fdir.
   objection: Terms are recognised by a hash of their postings, and nothing reports how many got the t56 tag. Round trip passes whichever side a term takes, so it cannot check this. The size (+370 MB over sb_containers, against a guess of about 400) is consistent but is not a count.
   would settle it: Count the tags and their postings and bytes on the full data.
   severity: low
6. claim: The mix fits the time target.
   objection: It depends on this query log and on MS MARCO dev traffic matching the training half. Traffic that shifts to other terms falls back to the slow containers path. Only 64/1 was timed, in a lab replay of kept terms, so the 32/1 and 128/1 rows are size only.
   would settle it: Replay with a different query set, then end-to-end search.
   severity: low
