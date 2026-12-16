# Morning report: dry run dry-20261215-2116 (2026-12-15, 21:16 to 21:23)

Stop reason: dry run complete. One task (20261215-05). Budget 1 h, about 7 minutes used.

**What the numbers are:** nothing tonight was a compression measurement. Results from this pipeline are size and
correctness only (total bytes and a lossless round trip); `decode_proxy_ns` is NA because there is no query-driven
access simulator yet. Tonight did not even produce a size row: `results.tsv` still holds only its header.

## 1. Summary

Tonight was a plumbing test of the overnight orchestrator, not research. The planner wrote a trivial task (add a
comment line to the `pairs` reference format), the coder made the edit, the test gate passed, and the benchmark job
was the orchestrator's fixed test job, which sleeps 240 s against a 180 s limit so that it has to time out. It did:
the orchestrator stopped its own process group with TERM at 181 s, the group ended cleanly, and the report, review,
devil's advocate, step back and pushes all ran. What this proves: the timeout and process-group stop path works.
What it does not prove: the path from benchmark to `summary.json` to a `results.tsv` row, which never ran. The
current best did not change at any geometry, and every 64/1 number in the notebook is still a size model, not a
frozen-benchmark measurement.

## 2. Tasks tried

| id | question | prediction | result | kept or dropped | claim status | reason |
|---|---|---|---|---|---|---|
| 20261215-05 | Does the orchestrator carry a trivial task from handoff to benchmark to report end to end? | `pairs` at 64/1 identical, byte for byte, to its existing results.tsv row | Gate PASS (coder's summary: 200 tests passed, 0 failed, 1 ignored). Job TIMEOUT at 181 s (limit 180 s), stopped by design. No rows, empty summary.json | DROP | provisional | No rows means no round trip to check. The prediction was also untestable: there was no prior `pairs` row to compare with (planner's fault) |

Devil's advocate on 20261215-05 raised five objections. Four led to downgrades: the prediction could not be tested,
so the claim is "no comparison made"; the run only tested the timeout path, so the claim is "timeout path works",
not "end to end works"; the byte accounting of `pairs` is unchecked; and the test count is the coder's summary,
with no full-data round trip. One was answered: no `pairs` number was placed next to the model rows. So the claim
stays provisional.

A detail worth knowing: the coder's job line asked for `--sleep-secs 240` itself, and the orchestrator replaced it
with its own fixed test job anyway. The job ran on the small `bs1_smoke.ciff` test file (dataset `smoke4`), not the
full MS MARCO data, even though the task said 64/1.

## 3. Method catalogue changes

None to sizes or rankings. The step back changed only how sure we are of some entries:

- Dense/sparse hybrid at 64/1 and the compact directory variant: "understood" is now read as provisional,
  because those numbers come from the BS1_1 size model and nobody has challenged them yet.
- Superblock high nibble (high 4 bits stored once per superblock, low 4 bits per document, plus corrections where
  a document's high nibble differs): "smallest so far" at 2.884 GB is provisional for the same reason.
- `pairs` (plain 5-byte position and value pairs, a sanity reference only): still no measured full-data row.

## 4. Current best per geometry, against SIMDBP

All lossless, offline size. None of these came from the frozen benchmark.

| geometry | best layout | total bytes | SIMDBP bytes | vs SIMDBP | source | kind |
|---|---|---:|---:|---:|---|---|
| 128/8 | T56 hybrid + fixed directory | 2,644,480,130 | 12.215 GB | 0.216 x | C2 | measured in hp-lab, latency-checked |
| 64/1 | superblock high nibble | 2,884,345,778 | 37.488 GB | 0.077 x | BS1_1 | size model |
| 32/1 | superblock high nibble | 2,922,388,242 | | 0.075 x | BS1_1 | size model |
| 128/1 | superblock high nibble | 2,858,876,625 | | 0.078 x | BS1_1 | size model |

(T56: store a 256-document group as position and value byte pairs if it has 56 or fewer nonzeros, otherwise
bit-pack it at the width of its largest value.) The 64/1 ratio is 2.884 / 37.488 = 0.077. The notebook does not
list the SIMDBP totals at 32/1 and 128/1, so only the ratios are shown.

## 5. Morning questions

| question | proposed program.md change | default applied |
|---|---|---|
| MORNING QUESTION (step back 2026-12-15), part 1: should the first real night start with reference rows before any new format, so every later number has a frozen-benchmark anchor? | Add to program.md: "the first real night records `pef` at 64/1, then `pairs` at 64/1, before testing any new format" | Yes, in that order. program.md itself is not edited until you answer |
| MORNING QUESTION (step back 2026-12-15), part 2: `parker_emails.md` holds only the template, so Parker's wording can't be checked. Can you paste his emails into it? | None (a data file, not program.md) | Use program.md as the record of what Parker wants |

A third point, not a formal question: the dry run never exercised the benchmark to `results.tsv` path. Default:
the first real task (`pef` at 64/1) serves as that proof, and its numbers are not trusted until a row appears and
matches the prediction.

## 6. Plan for the next session

1. `pef` (partitioned Elias-Fano positions, one byte per value) at 64/1 in the frozen benchmark on full data.
   Prediction: 3.152 GB within 0.5 % (the BS1_1 model figure), with a full round trip. This anchors the benchmark
   against the models and proves the results leg.
2. `pairs` at 64/1, plus a hand check on the smoke data (total = sum over levels of 4 + 5 x nonzeros, plus headers).
3. Superblock high nibble as a real format: does 2.884 GB hold? It is the smallest model and Parker's idea.
4. A reading task: map the alternating dense/sparse preprint (arXiv 2611.28555) onto our format interface. It is
   the one method family with no number at all, so it serves breadth.

## 7. What went wrong

- Failed runs: one, by design. Job 20261215-05 timed out at 181 s (limit 180 s) on the deliberate 240 s sleep.
  The orchestrator sent TERM to its own process group 87288 (members 87288 and 87290), and the group ended after
  TERM, so no KILL was needed.
- Usage-limit waits: one. planner-task hit a usage/rate limit at 21:16:43 (rc 1), slept 60 s, and succeeded on
  attempt 2 at 21:17:53.
- Permission refusals: none in the night log. While writing this report the planner's own shell (Bash) was refused
  under don't-ask mode, so I read the files with the file tools. Nothing was worked around.
- Disk and load: no events. Disk free stayed at 135 GB all night (floor for orchestrator offline jobs is 30 GB).
  Load1 peaked at 0.83 just before the job. MemAvailable stayed at 60 GB. Only user logged in: vishwath.
- Other: `research/handoffs/` is empty. That is expected, since the orchestrator copies HANDOFF.md there only when
  the next task starts.
