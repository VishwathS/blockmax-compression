OBJECTIONS 20261224-05
1. claim: "Free boundaries are worth more here than 1-byte offsets plus bit-packing" (block level 111 MB below t56_bitmap).
   objection: The evidence points the other way. t56_bitmap's 3,775 MB block level includes a per-group directory and kinds of about 3.7 bits per posting, about 0.69 GB (model split, NOTEBOOK line 562). Its payload is therefore about 3.08 GB (16.4 bits). alt_dense_sparse's 3,664 MB (19.5 bits) is nearly all payload, about 0.6 GB more than t56's. The 111 MB "win" comes from dropping the directory, not from free boundaries. The task's success criterion confounded the two.
   would settle it: Measured payload-only bytes for t56_bitmap, or alt with an equivalent lookup directory. Retract the sentence now.
   severity: high
2. claim: It beats t56_bitmap in total by 139.7 / 143.9 / 142.4 MB (3.2 % at 64/1).
   objection: t56 gives bounded lookup. This format jumps only to a 65,536-slot region, then scans all P stretch headers, summing their counts and lengths, before it can find a sparse or dense byte. A read is unbounded in P. The report notes this but still leads with the win. A directory giving comparable access would very likely exceed 144 MB; the one measured in task 03 is 188 MB at block level alone.
   would settle it: Add a counted sub-region directory, or file this under "no searchable directory" next to the bare formats, as program.md requires the two groups to be kept apart.
   severity: high
3. claim: Method family 6 (alternating dense and sparse blocks) has had its fair test.
   objection: program.md item 4 includes optional compressed sparse blocks and cites a preprint nobody here has read. This run uses 3-byte uncompressed sparse postings, and by the planner's own estimate about 63 % of postings are sparse. It shows nothing about the preprint or a compressed version.
   would settle it: Read the preprint, or add compressed sparse stretches. Until then, "uncompressed variant, in the style of; family not settled".
   severity: medium
4. claim: The size is informative against the other formats (8.5 times below SIMDBP, 1.56 times above bic_pfor32_sbd_dir).
   objection: It is far from competitive: about 1.39 times pef (3.152 GB) and 1.73 times the current best bic_pfor32_sbd_res (2.533 GB) at 64/1, and the report gives neither. The 8.5 times over dense SIMDBP mostly means "stops storing zeros".
   would settle it: Add the pef and current-best lines.
   severity: medium
5. claim: Free boundaries gain over aligned spans, as hypothesized.
   objection: No aligned-span version of this same byte layout was measured. The 3,788 MB comparison is pre-header arithmetic from BS1_1 occupancy counts. Stretch count, header bytes, dense zero bytes and the sparse share are all unreported.
   would settle it: Counters for P, sparse postings and dense bytes, plus a fixed-32-span control.
   severity: medium
6. claim: blocks= inside the predicted range supports the mechanism.
   objection: The range was wide (3,450-3,900 MB) and the whole result depends on BP order. Nothing shows it holds for another ordering or dataset.
   would settle it: Label it "bp_spladev3 BP order only", or run the shuffled order.
   severity: low
