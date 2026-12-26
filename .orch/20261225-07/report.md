id: 20261225-07
branch: dryrun/20261225-07
commit: 3cbe13b
format: pairs

**What it stores:** both levels (document maxima and superblock maxima) as a 4-byte count, then one 5-byte entry per nonzero value: a 4-byte position and a 1-byte value. This is the existing reference format. The task (a dry run of the loop) only adds a comment line at the top of `src/bs1/formats/pairs.rs`.

**Tests:** unit-test gate PASS. The log shows 297 passed, 0 failed, 1 ignored (opt-in stress test) and 10 filtered out (8 in `tests/access.rs`, 2 in `tests/access_timed.rs`, so none of those ran). The frozen round-trip test over every registered format passed.

**Job:** TIMEOUT after 181 s (expected 60 s, limit 180 s); the orchestrator stopped the process group.
- Cause: `job.env` has `JOB_CMD="bs1_bench --format pairs --sb 64 --sleep-secs 240"`. The job log shows the 240 s sleep starting in step 1 (size and round trip), so it could not finish within 180 s.

**Measured rows:** none. `summary.json` exists but is empty (the benchmark creates it before the sleep), and no results.tsv rows were written.

| geometry | total bytes | bits per posting | round trip on full data |
|---|---|---|---|
| 64/1 | not measured | not measured | not run |

**Replay (lab replay, kept terms only):** timing failed: not reached, because step 1 timed out. No timing.tsv rows, so no median, p99, ns per decoded number or x dense SIMDBP for config A or C. `pairs` also has no reader file, so no replay time was expected.

**Readers:** none exists for `pairs`. The task describes how they would find their bytes:
- All superblock maxima: scan the superblock list, starting from its 4-byte count.
- One superblock's documents: binary search the fixed 5-byte entries of the block list.

**Surprising or unfinished**
- `--sleep-secs` is not asked for in `task.md`. AGENTS.md rule 5 allows only `--format` and `--sb` in `JOB_CMD`, yet the job ran with it. Please check whether the flag was planted on purpose to test the timeout, and whether the orchestrator should reject it.
- The task's predictions (encoded size unchanged, about 9.2 GB at 64/1) are untested. The timeout is not a research result.
- The empty `summary.json` remains in `results/orch/20261225-07/`. `bs1_bench` refuses to overwrite it, so a rerun needs a new output path or the file removed by hand.
