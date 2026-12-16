# Why: the important decisions so far, with reasoning and the alternatives rejected

Seeded 2026-12-15 from `~/lsp-work/loop/research_log.md`, `~/lsp-work/checkpoints/` and `decisions.tsv`.
Raw context for the planner (research-planner.md section 2b): when this file and a summary disagree, check the
source named in each entry; the source wins. Add an entry for every new decision of this weight (not for every
KEEP/DROP; those are in `decisions.tsv`). Each entry: decision, date, source, reasoning, alternatives rejected and
why, and what would reopen it.

Terms used below: "SIMDBP" = Parker's format, every 256-value group bit-packed at its widest value. "T<n>" = a
hybrid layout that stores a group as (position, value) pairs when it has n or fewer nonzeros, and SIMDBP-packed
otherwise. Geometry "128/8" = superblocks of 128 documents over blocks of 8; "64/1" = superblocks of 64 over
single documents. Configs: A = k 1000, gamma 1000, beta 0.33, mu 1e-4; B = beta 1, mu 1 (retired);
C = k 10, gamma 250, beta 0.33, mu 1e-4. "Paired" = candidate and SIMDBP timed in the same process, alternating
batches; "separate-process" = each variant its own `search` run.

---

## 1. Compare against Parker's SIMDBP, never against raw bytes

- **Decision:** every size or speed claim for Parker is stated against SIMDBP at the same geometry (and against
  the current best). Source: Parker's emails as summarised in program.md; research-planner.md section 1.
- **Reasoning:** raw 8-bit grids are not what anyone would ship; a "-90 % vs raw" number says nothing about
  whether a layout beats what Parker already has. SIMDBP is the format his search code actually reads.
- **Rejected:** raw bytes as the baseline (inflates every result); the compressed inverted index (~1.5-2 GB) as
  the baseline (its container contents were never verified, BS1_1; kept only as a reference line).
- **Reopen if:** Parker asks for a different reference.

## 2. The paired harness, and "provisional until confirmed in separate processes" (2026-11-22 to 11-24)

- **Decision:** loop candidates are timed in the paired harness (hp-lab `paired_bench`, both sides sharing one
  search state, bootstrap CI plus a between-run drift term), and a KEEP from it is only **provisional** until a
  separate-process run (C1, C2) confirms it. Source: research_log entry 0 and addendum; C1.md; C2.md.
- **Reasoning:** the first A/A run showed a bias of A -0.36 %, B -0.84 % from nothing but separate decoder
  buffers per side; sharing one `ParallelSearchState` removed it. The within-run CI was too narrow at A (two
  identical A/A runs moved 0.30 pp), so a drift term was added. Paired A then read 0.2-0.8 pp more favourable than
  separate processes (entry 0 caveat; C1 0.1-0.6 pp; C2 0.3-0.8 pp), so paired numbers alone cannot confirm a
  layout that sits near a latency limit.
- **Rejected:** separate-process runs for every candidate (3-6.5 h per grid, C1/C2: too slow for a loop);
  the IQR rule (replaced by the bootstrap CI, which catches the per-side bias clearly); trusting paired A alone.
- **Reopen if:** a calibration (A/A) moves the drift beyond the assumed value (CAL2 measured C at 0.17 pp, the
  `p5.patch` to adopt it was written but not applied).

## 3. T32 as the first hybrid threshold (L1, 2026-11-15)

- **Decision:** `--thr-blocks 32` (T32: sparse groups as pairs if at most 32 nonzeros, dense groups keep
  SIMDBP's own words, read with SIMDBP's decode-cache loop) became the best variant at 128/8. Source: L1.md,
  L2.md, L3.md, L4.md; research_log entry 0 (reproduction).
- **Reasoning:** picked by the fixed rule among the memory-saving variants: A +0.8 %, B +1.2 % vs SIMDBP with
  4.06 GB of block maxes (SIMDBP 12.2 GB). It reuses SIMDBP's read loop, so per-read work is unchanged; L4's perf
  showed its whole block-max path costs the same as SIMDBP's at B. Reproduced in L2 (+0.7 / +1.0 %) and in the
  paired harness (stage 3 A -0.44 %, B +0.72 %).
- **Rejected:** T64 (tied at A, +2.9 % at B, so B broke the tie; 3.58 GB); R and S, the hybrid cursor variants
  (smaller block rows, 1.98 GB, but A +3.7 to +4.0 % from the extra per-read and empty-group checks); window
  extract (faster, but not a memory saving, so not a candidate); BSB = T32 + PHR superblocks (3.14 GB, but +4.6 %
  A / +3.4 % B, L3).
- **Later:** the threshold moved up once the read path got cheaper (entries 5-7: T40, T44; T48 failed held-out
  B at +1.92 %). With fdir (section 5) the sweep went to T56. T32 is the historical start, not the answer.

## 4. Prefetch only on a group change (pf-skip) (research_log entries 3-4, 2026-11-22)

- **Decision:** keep 16-bit relative group offsets (`--thr-off16`, -254 MB, -7.7 %) only together with
  `--thr-pf-skip`: `Dec::prefetch` returns early when the next read is in the group already cached.
- **Reasoning:** off16 alone hit the size prediction exactly but cost B +6.18 % (stage 3 FAIL). Reading the code
  explained it: the T bound loop calls `prefetch` on every read, and `prefetch` computed the group offset each
  time, so off16's extra dependent load landed on the per-read path, while ~90 % of B reads stay in the cached
  group (K1). Skipping that work turned the result around: same size, B +0.50 % (1.21 pp faster than the previous
  best). This was the third confirmation of the lesson "per-read work in the bound loop dominates config B"
  (also entries 1 and 9).
- **Rejected:** dropping off16 (would give up 254 MB for a cause we could name and remove); window extract on T
  dense groups (entry 1: B +16 %, same per-read cost problem); a const-generic read loop (`--thr-cg`, entry 8: B
  gain did not replicate across T in entry 10, so it stays unconfirmed).
- **Reopen if:** a layout's reads do not cluster within a group (the skip would then rarely fire).

## 5. Fused directory (fdir) and T56+fdir as the confirmed 128/8 best (entries 12-15; C2, 2026-11-24)

- **Decision:** T56 + `--thr-superblocks 32 --thr-off16 --thr-pf-skip --thr-fdir` is the confirmed 128/8 best:
  2.644 GB of block maxes (-78 % vs SIMDBP), separate-process A +0.79 %, B -1.39 %.
- **Reasoning:** fdir packs base offset, header bytes and 16-bit offsets of 32 groups into one 100-byte chunk, so
  a group lookup touches about 2 adjacent cache lines instead of 3 scattered arrays. It made B faster than SIMDBP
  and moved the T knee from 44-48 to at least 56. C2 confirmed T48/T52/T56+fdir in separate processes, with
  byte-identical rankings everywhere.
- **Rejected:** T44+fdir in the loop (entry 12: rejected by the reviewer for a held-in to held-out B shift of
  1.17 pp, even though the shift favoured it; it passed in C2 as a control); packed sparse pairs (entry 9: -2.4 %
  bytes for +1.1 pp A and +5.1 pp B, decoding a bit stream on every sparse-group visit); TS48 superblock threshold
  (entry 11: -80 MB for +0.38 pp A, superblock bounds are computed for every query).
- **Caveat that still holds:** the A margin was thin under the old +1 % A limit (rep-to-rep noise ~0.7 pp).
- **Reopen if:** end-to-end search at block size 1 is possible and the 128/8 numbers need re-anchoring.

## 6. Superblock collapse dropped at 128/8 (SBC1, 2026-11-24)

- **Decision:** do not collapse "tight" superblocks (drop their 16 block maxes and use the superblock max).
  Parker's idea; tested offline.
- **Reasoning:** tight superblocks are rare. Only 1.9 % of nonzero superblocks have avg/max >= 0.5, and 47 % have
  a single nonzero block, so collapsing them hands the max to 15 empty blocks. The good rules save 55-158 MB
  (2-6 % of the 2.64 GB) at +2.2 to +4.9 % looser bounds; collapsing everything saves 1,635 MB but bounds get about
  4x looser (+312 %). The bitmap marking collapsed superblocks costs more than the mild rules save.
- **Rejected:** the aggressive rules (too loose for any approximate search); collapse on top of relative
  quantization (SBC2: only 14-91 MB more, looseness 0.25-2.7 % to 5.1-6.6 %).
- **Reopen if:** at block size 1 the superblock structure changes enough (program.md backburner keeps it).

## 7. Relative quantization dropped (SBC2 offline, RQ1 end to end, 2026-11-24/25)

- **Decision:** do not adopt storing each block max as a k-bit fraction of its superblock max. It is lossy, so it
  is also outside the lossless block-size-1 phase. NOTEBOOK status: "understood, not adopted".
- **Reasoning:** SBC2 predicted -240 MB at k = 4 with +0.5 % looser bounds. End to end (RQ1) it failed:
  - k = 4 (top 5 % of terms kept 8-bit): A +6.1-6.2 %, and the quality gate failed at A (recall@1000 -0.00086,
    limit 0.0005);
  - k = 3 and k = 4 on all terms: over the +10 % latency ceiling at A (+12.2 %, +15.8 %);
  - k = 5 passed (-174 MB, A +3.7 %, C +5.9 % vs the T56+fdir anchor), but
  - the k = 8 control, which has identical bounds to T56+fdir, still cost A +1.9 %, C +4.0 % vs SIMDBP: the extra
    read of the superblock max per (term, window) is a fixed cost that uses up much of the budget before any
    looseness. The looseness proxy from SBC2 did not predict latency in an approximate search.
- **Rejected:** k = 5 as a "safe" variant (-174 MB for about +4-6 % latency, and lossy, not worth it now);
  path (a) (separate decoder for M; path (b), caching M from the superblock stage, was 1.7 pp faster at C);
  ceil bound (floor(q*M/L) is never looser and makes k = 8 exactly lossless).
- **Reopen if:** a layout gets M for free on the block read path (no extra lookup), or Parker asks for lossy
  bounds explicitly.

## 8. Latency budget: +10 % at configs A and C, config B retired (Parker; P4 applied 2026-11-25)

- **Decision:** a candidate may be up to about +10 % slower than SIMDBP (about 200 us per query at k = 1000) at
  A and at C, if the size reduction is worth it. B is retired. Source: Parker (decisions.tsv), P4.md,
  CODEX_ONBOARDING.md, program.md.
- **Reasoning:** Parker said size matters most and speed is a budget, not a target. The old limits (A <= +0.6 %,
  B <= +2 %) blocked every size step after T44 (entries 8-11 all failed on A by tenths of a percent). C (k = 10)
  is closer to how the index is used than B (beta 1, mu 1).
- **Rejected:** keeping the tight limits (would rule out most size ideas); a relative-to-best ceiling only (a
  chain of KEEPs could drift; P4 kept the step-7 rule "at most 2 x noise + 1 pp slower than the best" on top).
- **Known risk:** a chain of KEEPs can drift up to +10 % overall (P4 "things to know"); each session's anchor
  shows where the best stands.

## 9. Move to block size 1, studied offline (BS1_feasibility 11-25, BS1_1 and BS1_2 12-10)

- **Decision:** the project's direction is geometry S/1 (64/1 first, then 32/1, 128/1), where the block level
  holds one value per document, so block maxes are the term's postings and no forward index is needed. The work
  is an offline streaming study of exact bytes, not index builds. Source: Parker (program.md "Direction"),
  BS1_feasibility.md, BS1_1.md, BS1_2.md.
- **Reasoning:** Parker considers the separate forward index a dead end in this design. At 128/8 the best layout
  already cut block maxes to 22 % of SIMDBP; at block size 1 the question becomes "how small can the whole index
  get". Feasibility showed the current builder cannot produce a 64/1 index on nairobi (raw range data 255-261 GB;
  SIMDBP's builder reserves about 511-523 GB of virtual memory for range buffers; and it still builds a forward
  index), so the first step had to be a bounded, streaming study of the CIFF. BS1_1 then showed SIMDBP itself is
  terrible here (37.488 GB at 64/1, mostly packed zeros) and several exact layouts land at 2.9-3.2 GB, below
  Parker's ~5.5-6 GB estimate.
- **Rejected:** a full `ciff2bmp` build at 64/1 (does not fit the machine); continuing to tune 128/8 (diminishing
  returns: T56 to TS48 to packed pairs all gave tens of MB); forward-index work (Parker: dead end); T56 with a
  fixed directory at 64/1 (6.939 GB, directory entries for empty groups dominate; compact directories cut it to
  4.524 GB in BS1_2, still 1.4 GB above PEF).
- **Reopen if:** a builder that streams rows with bounded memory exists (then end-to-end search at 64/1 becomes
  possible, and lab sizes must be confirmed there).

## 10. The frozen benchmark, and size-and-correctness only overnight (2026-12-15)

- **Decision:** every overnight number comes from `examples/bs1_bench.rs` (FROZEN, with `src/bs1/mod.rs` and
  `tests/bs1_formats.rs`). It streams the full CIFF, encodes every term with one format behind the `Bs1Format`
  interface, counts exact stored bytes of both levels (every header and directory), round-trips every term, and
  writes the `results.tsv` row itself. `decode_proxy_ns` is NA until a query-driven access simulator is built in
  a supervised session. Source: latest_output.md (2026-12-15), program.md, decisions.tsv, NOTEBOOK.md.
- **Reasoning:** an unattended loop with an agent writing both the format and the measurement could
  (accidentally) make a format look smaller by not counting bytes or not checking all terms. Freezing the
  measurement, the interface and the generic tests, and having the script write the row, removes that. Speed is
  excluded because lab speed misled this project twice:
  1. **Random-window lab ranking flipped end to end** (F3 / iterations F-I, then J1/J3 and K5). The codec lab timed
     uncached decodes of random 16-document windows and ranked the Idx8 hybrid ahead of SIMDBP. In search (J1) the
     hybrid was +4.49 % at A and **+117.7 % at config B** (beta 1, mu 1); K5 lists it as +118.5 %. Search reads
     sorted, clustered windows per term (89.8 % of B reads hit the term's current 256-value group, 9.78 windows per
     group visit), where SIMDBP's cached group unpack wins; the random lab bench had 0.02 % of reads in the current
     group. K5's "which F-I lab conclusions survived" table shows several more flips (Idx8 vs ParkerHybridRepro,
     the empty-window mask, prefetch).
  2. **The K2 replay under-predicted real cost about 8x.** Rebuilt with the real access order, the replay put the
     Idx8 group-mode cost at about +1 ms per query at B; the real cursor cost +8.5 ms (K3 finding 4). At A it
     predicted ~+45 us and search showed ~+95 us. It calibrated the decode kernels but not the cost of the hp-lab
     cursor and loop around them, and it also mis-ranked window extract against group decode.
  A decode timing without a realistic access pattern and the real loop around it would steer the search.
- **Rejected:** the BS1_1 / BS1_2 size models in `examples/bs1.rs` (they model bytes rather than storing them, and
  round-tripped only 63 sampled terms; expect small differences, for example a 12-byte vs 4-byte PEF row header);
  letting the coder report its own sizes; a lab decode-time proxy overnight; index builds or search runs overnight
  (need Vishwath).
- **Reopen if:** the access simulator exists and is validated against end-to-end search.

## 11. KEEP every working format; "best" tracked separately (2026-12-15)

- **Decision:** merge any format that passes the unit tests and the full round trip on all terms, even if not the
  smallest; DROP only broken or byte-identical work. Source: decisions.tsv, program.md.
- **Reasoning:** Parker wants breadth and understanding first; findings are combined later (for example, per-term
  codec choice needs every candidate codec available). A catalogue of working code is worth more than a single
  winner at this stage. The orchestrator refuses a KEEP unless gate PASS, job rc 0 and every row "yes".
- **Rejected:** keeping only the current best (the 128/8 loop's rule; it discards information the combination
  step needs).

## 12. Orchestrator disk floor 30 GB for offline jobs (2026-12-15)

- **Decision:** `orch/run_night.sh` offline jobs need 30 GB free instead of 150 GB. User decision.
- **Reasoning:** the jobs write only kilobytes (results rows, summaries); 150 GB was set for index builds, and the
  shared disk is often below it, which would block every night.
- **Rejected:** keeping 150 GB (no night could run); no floor (other users' disk use varies a lot).
