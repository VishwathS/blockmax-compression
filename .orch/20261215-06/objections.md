OBJECTIONS 20261215-06
1. claim: "The PEF size model from BS1_1 holds when real bytes are stored, within 0.5 %."
   objection: The match is built in, so it does not confirm the model. Measured minus model is exactly 229,104 B at both levels and all three geometries: blocks 2,640,424,361 vs 2,640,195,257, and superblocks at 64/1 511,781,487 vs 511,552,383. That is 8 B × 28,638 terms, the header difference the hypothesis already named. Both numbers come from the same code: `examples/bs1.rs:154` uses `PartitionedEf::position_bytes` and the format uses `PartitionedEf::encode_postings`/`to_bytes` (`src/lab/pef.rs`). The model's partition costs are also tied to the encoder by `debug_assert_eq!(..., cost, "cost model")` at `pef.rs:344`, though that check only runs in debug builds. The run shows the serializer adds exactly the 3×u32 header. It says nothing independent about whether PEF is a good size estimate.
   would settle it: Record the result as "serialization equals cost model + 8 B/term/level". Do not call it validation of the model. An independent check would be a second implementation, for example PISA's PEF on the same CIFF.
   severity: medium
2. claim: "Against SIMDBP at 64/1 (37.488 GB): about 0.084 x" (HANDOFF Task §3, and the comparisons that will follow from it).
   objection: 37.488 GB is a BS1_1 model number (program.md table, "came from size models in examples/bs1.rs"). It has never been measured by the frozen bs1_bench, so this compares a measured number with a model number. SIMDBP at block size 1 is also a dense one-value-per-document layout, a strawman for sparse data. The more relevant reference is the compressed inverted index at ~1.5–2 GB (program.md:28). pef's block level alone is 2.64 GB, already 0.6–1.1 GB above that.
   would settle it: Add a SIMDBP format to bs1_bench and measure it at the same geometries. Report pef against the inverted-index reference as well as against SIMDBP.
   severity: high
3. claim: `pef` is "Partitioned Elias-Fano ... Ottaviano and Venturini 2014" and is a fair reference for later formats.
   objection: This is a simplified lab variant, not O&V's PEF:
   - Cut points fall only every GRAIN = 32 elements, and partitions are capped at MAX_PART = 1024 (`pef.rs:40-42`). O&V's partitioning is a (1+ε)-approximate DP over every cut point (`pef.rs:11-14`).
   - The top level is stored as plain u32 upper / rank / offset plus a u8 kind: 13 B per partition, with no Elias-Fano coding of the top level.
   - Values take a plain byte each, about 1.50 GB of the 2.64 GB block level.

   A weak reference makes every later "beats pef" claim look better than it would against a strong PEF.
   would settle it: Label it "lab PEF (simplified)" in NOTEBOOK and results. Report the positions-only bits per posting at the block level, (2,640,424,361 − 1,500,950,638) × 8 / 1,500,950,638 ≈ 6.07, and compare it with published PEF docid bits for BP-ordered MS MARCO, or with PISA on this CIFF.
   severity: medium
4. claim: "128/1 was smallest. All savings came from the superblock list." (Report)
   objection: This reads like a geometry recommendation, but it is size only, and decode_proxy_ns is NA. Larger superblocks give looser upper bounds and so less pruning in search. The smallest geometry may well be slower end to end. The superblock list is also stored as a second independent PEF of positions, although its positions are fully derivable from the block level (p / sb). So 362–704 MB of the "reference" is redundant by construction, and later "position sharing" formats (family 7) will show inflated gains against it.
   would settle it: State that 128/1 is smallest in bytes only, with no claim about search cost. Also report a pef variant whose superblock level stores only maxima, with positions derived from the block level, so family-7 gains are measured against a fair reference.
   severity: medium
5. claim: These rows are "the reference rows" that all later formats are compared against (program.md:36).
   objection: program.md asks for BOTH `pairs` and `pef` as the first task. Only pef was run (`job.env`: `--format pef`). The SIMDBP baseline, which program.md says is the comparison for Parker, has no measured row either. results.tsv therefore has one weak reference and no measured baseline.
   would settle it: Run bs1_bench for `pairs`, and add SIMDBP as a format, before any later result is ranked.
   severity: medium
6. claim: "Round trip: yes on all terms" means the format is lossless on the data.
   objection: bs1_bench drops postings with impact 0 while parsing (`bs1_bench.rs:145`, `if value != 0`). "All terms round-trip" therefore means all nonzero postings. The bits-per-posting denominator, 1,500,950,638, also counts nonzero postings only. If the CIFF contains zero-impact postings, the denominator and the claim of losslessness are both narrower than they sound. Separately, the optional edge-case unit tests named in the task (single posting, a full superblock, doc 8,841,822) were not added (`git diff --stat explore/bs1 f2c9793`: no code or test files changed).
   would settle it: Report how many CIFF postings have impact 0, and state "lossless over nonzero postings". Add the three edge-case tests.
   severity: low
7. claim: The pef result stands for block-max storage in general (it seeds "Current best per geometry").
   objection: These are one dataset (SPLADE v3 on MS MARCO), one model, and one document order (BP). PEF depends heavily on the clustering that BP ordering produces. Under shuffled order the position cost could rise sharply, and the ranking against dense layouts could reverse. There is also no evidence on read cost: finding one document's value needs a binary search over partition bounds, then select inside an EF partition, then a value index from the rank. That is a chain of dependent lookups, and none of it is measured.
   would settle it: Mark the result as specific to bp_spladev3. Run it on a shuffled-order CIFF when one exists. Do not make speed claims until the access simulator exists.
   severity: low
8. claim: Byte accounting is complete ("excl_term_dictionary").
   objection: Each term-level's universe n, and the per-term offsets for its two byte vectors, are supplied by the caller and not counted (`pef.rs:356`, "n is not stored"). For pef this is negligible, about 0.46 MB. But formats with many tiny per-term sections could gain unevenly from the same exclusion.
   would settle it: Keep the exclusion uniform and documented. Add a fixed per-term-level charge, for example 8 B, when comparing formats whose sizes differ by less than ~1 MB.
   severity: low
