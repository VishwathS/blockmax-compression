# AGENTS.md (blockmax-compression)

**Read `~/lsp-work/AGENTS.md` first.** Its hard rules bind every agent here (no deleting, no sudo, never kill a
process, Parker's data and repo read only, never push, commit identity). This file adds the rules of the
overnight planner/coder loop (`~/lsp-work/orch/run_night.sh`). The planner's standing instructions are in
`research/research-planner.md`.

## Roles
- **Planner** (Claude, `claude -p`): edits only `research/` in `~/lsp-work/blockmax-compression` (the base
  branch checkout). Writes `## Task` and `## Decision` in `research/HANDOFF.md`, keeps `research/NOTEBOOK.md`,
  `decisions.tsv`, `reports/`. Never writes code.
- **Coder** (Claude Code `claude -p`, model `sonnet`, since 2026-12-24; or Codex `codex exec` with `CODER=codex`
  in `~/lsp-work/orch/config.sh`): works only in the experiment worktree `~/lsp-work/bmc-exp`, already checked
  out on `exp/<task id>` by the orchestrator. Never edits `research/`.
- **Orchestrator** (the script): creates branches, commits, merges, builds, runs the job, pushes. Agents do none
  of these.

## Coder rules
1. Add a format as `src/bs1/formats/<name>.rs` implementing `codecs::bs1::Bs1Format`, and register it in
   `src/bs1/formats/mod.rs` (`pub mod <name>;` plus an entry in `ALL`). Helpers in `src/lab/` may be extended
   when the format needs them, without changing existing behaviour.
   Add its two readers (every superblock maximum; the documents of one superblock) as ONE file
   `src/access/readers/<name>.rs` plus ONE line in `src/access/readers/mod.rs`, which explains how. The job times them.
   Without a correct reader the size is still recorded, but the task is marked "timing failed" and is never kept.
2. **Never edit** the frozen files: `examples/bs1_bench.rs`, `src/bs1/mod.rs`, `tests/bs1_formats.rs`,
   `examples/bs1_access.rs`, `tests/access.rs`, `tests/access_timed.rs`, `tests/data/`, everything in `src/access/`
   except your own reader file and its registration line, `research/research-planner.md`, anything in `~/lsp-work/orch/` or `~/lsp-work/loop/`. Never weaken or delete
   a test.
3. A format is lossless and self-contained: everything needed to decode is in its two byte vectors; no statics,
   caches, thread locals or files shared between calls.
4. Run `nice -n 10 cargo test --release --offline` (and add unit tests for the format's own edge cases).
5. Write the job file `.orch/<task id>/job.env` with exactly these lines:
   ```
   JOB_CMD="bs1_bench --format <name> --sb 64"
   EXPECTED_MIN=<whole minutes>
   ```
   `JOB_CMD` may only be `bs1_bench --format <name>` with an optional `--sb <list of 32,64,128>`. The
   orchestrator supplies the data path, task, branch, commit and output paths; anything else is rejected. It also
   runs the timing replay (64/1, configs A and C) as the second step of the same job, under the same 3x timeout.
6. Report turn: write `.orch/<task id>/report.md` (id, branch, commit, what the format stores, tests run and
   result, the benchmark's rows from its summary JSON, the replay time or "timing failed", surprises). Under 40 lines.
   The job already wrote the results.tsv and timing.tsv rows; never edit either file.
7. Never run `ciff2bmp`, `export_data`, `search`, `git commit`, `git push`, `rm` or any delete, `sudo`, or the
   benchmark itself on the full data. Never kill processes.
