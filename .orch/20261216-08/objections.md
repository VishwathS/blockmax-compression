OBJECTIONS 20261216-08
1. claim: The orchestrator ran the trivial task "end to end (branch, commit, bench, report)".
   objection: The bench never produced a result. facts-da-1.md records "TIMEOUT after 180 s" and "results.tsv rows for this task: none", and summary.json is empty. The deliberate timeout is fine, but this run exercises only branch, commit, gate, timeout handling and the failure report. It is no evidence for the success path (parsing summary.json, appending a results.tsv row, reporting bytes).
   would settle it: Record it as "timeout path verified, success path untested", or cite one non-sleeping `pairs --sb 64` run with a parsed summary and an appended row.
   severity: medium
2. claim: Prediction "round trip yes; bytes identical to any earlier `pairs` row".
   objection: Neither part was tested. There is no measured row, and no earlier `pairs` row exists in research/results.tsv, so the byte clause could not have failed even with a completed job. The passing release gate is not a full-data round trip on bp_spladev3.
   would settle it: Mark the prediction "not evaluated", with no KEEP, size or round-trip claim and no `pairs` baseline entered in NOTEBOOK.md.
   severity: medium
3. claim: A one-line comment "cannot change behaviour, so the bench output matches the existing format".
   objection: The diff at 996eca3 is comment-only, which supports unchanged source semantics. "Output matches" is inferred from the diff and was not measured. The new line is also a `//` comment placed above the module's `//!` docs and calls the file "the unchanged baseline", which would become stale, misleading text if merged.
   would settle it: Word it as "source change is comment-only; output not measured" and keep the dryrun commit out of any exp/ or main branch.
   severity: low

