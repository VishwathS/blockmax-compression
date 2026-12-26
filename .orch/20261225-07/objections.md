OBJECTIONS 20261225-07
1. claim: A comment changes no code, so `pairs` bytes are "0 bytes different from before the edit" (HANDOFF task, points 2, 3 and 5).
   objection: This is untested and had no baseline. The job produced no bytes (facts: "results.tsv rows for this task: none"). No `pairs` row exists in results.tsv from before the edit either; NOTEBOOK says `pairs` "still has no row". So the stated measurement, "against `pairs` before the edit", could not have been made even if step 1 had finished. The one-line diff to `src/bs1/formats/pairs.rs` supports "no source behaviour change", not a measured byte identity.
   would settle it: A `pairs` run on the base commit and on 3cbe13b with the same input, comparing block and superblock bytes. Otherwise word the claim as "by inspection of the diff, not measured".
   severity: medium
2. claim: Full CIFF at 64/1 would be about 9.2 GB (estimated).
   objection: No run backs it. The block level follows from arithmetic (1,500,950,638 postings x 5 B = about 7.50 GB, using the postings count in results.tsv). The remaining 1.7 GB assumes about 340M superblock entries, and the task does not show that count. It must not enter the catalogue or be used as a reference row.
   would settle it: A completed `pairs` job at 64/1, or the occupied-superblock count written next to the estimate.
   severity: low
3. claim: The unit-test gate passed, including the round-trip test over every registered format (Report 07).
   objection: The counts check out (297 passed, 1 ignored, 10 filtered in 20261225-07.gate.log). This is not a round trip on the full data, which never ran, and `tests/access.rs` and `tests/access_timed.rs` ran 0 tests. The report states both facts, so the only risk is a later summary quoting "round trip passed" for this task.
   would settle it: Record the task as "failed: timeout, nothing measured", with no round-trip or size status.
   severity: low

