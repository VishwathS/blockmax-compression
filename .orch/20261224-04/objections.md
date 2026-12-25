OBJECTIONS 20261224-04
1. claim: Cutting each list at 64 does not save space (+398.9 MB).
   objection: The layout stores information it already has. The first list marks which documents are at the cap, yet the second list BIC-codes their document ids again over the whole document space, about 295 MB by the task's own unmeasured prediction. With a sentinel (values of 64 and above stored as "see second list", excess kept in first-list order) the second list needs no positions and no count. The loss would then be very roughly 100 MB (estimated), and the split between stretches of chunks could change too. The result rejects "two independent posting lists", not clipping.
   would settle it: Measure the sentinel variant, or at least second-list positions coded as ranks among the capped entries. Scope the claim to this layout until then.
   severity: high
2. claim: clip64 is smaller than sb_high_nibble by 118.6 / 100.2 / 95.2 MB.
   objection: This is misleading; the sign reverses at block level. From results.tsv, clip64 blocks are 2,678.0 MB against sb_high_nibble's 2,535.1 / 2,602.1 / 2,658.8, so clip64 is larger by 142.9 / 75.9 / 19.2 MB. It manages this despite using BIC positions, which are about 194 MB smaller than sb_high_nibble's PEF positions (estimated). The whole total "win" comes from sb_high_nibble's stored superblock positions (704 / 512 / 362 MB against 443 / 336 / 248). The "different position code" caveat does not warn that the value split is clearly worse.
   would settle it: Delete the comparison, or restate it per level with the reversal.
   severity: high
3. claim: Term impact clipping (Vishwath's item 3, Mackenzie et al.) has had its size test.
   objection: program.md says "Try 2 cutoffs" and only 64 was run, a cutoff that puts 22.5 % of postings in the second list. The curve over cutoffs is unknown, and a higher cut duplicates far fewer positions.
   would settle it: A second cutoff (for example 128), preferably with the no-duplicate-position layout. Until then, "cutoff 64 only, provisional".
   severity: high
4. claim: The loss matches the predicted mechanism (6.2-bit capped values, plus a second list of about 295 + 262 MB).
   objection: Only the total block bytes were measured. There is no split into first and second list or positions and values, and the 6.25-bit bound was not checked, as the report admits. A total near 2,665 MB can come from offsetting errors, so the mechanism is assumed.
   would settle it: Per-part byte counters from an example run on the real data or a stated sample.
   severity: medium
5. claim: The result shows what clipping costs at block size 1.
   objection: The method is meant to buy tighter bounds and faster traversal, and neither was measured. A block-max "tighter bound" benefit may not even exist at block size 1, where the value is exact. The finding is about bytes for this dataset, BP order and position coder only.
   would settle it: Wording limited to size. No claim about the method's usefulness.
   severity: low
6. claim: The loss against bic_pfor32_sbd (+14.7 to +15.8 %) is the headline gap.
   objection: The current best bare format is bic_pfor32_sbd_res. Against it the gap is about +552 / +481 / +425 MB, which the report does not give. The baseline it did use is the right one for isolating the change.
   would settle it: Add the current-best line.
   severity: low

