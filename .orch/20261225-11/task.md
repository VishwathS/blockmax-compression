id: 20261225-11
expected_minutes: 8
hard_limit_minutes: 24
geometry: 64/1

Format name: `t56_bitmap`. It EXISTS and is registered as a format; this task adds only its readers. That is on purpose
(program.md queue item 3, first half): the layout has a size row but was never timed. Do not change its bytes, and do not
register a second name.

1. Question: does a directory with entries only for non-empty groups (4.529 GB) read as fast as the fixed directory with an
   entry for every group (`t56_fdir`, 6.939 GB)?
2. Hypothesis and mechanism: the group bytes are the same; only the way to find a group differs. Here a reader tests one bit,
   and only if the group exists counts set bits to get its rank. Most document groups are empty (about 82 %), and for
   those one bit test in a 4.3 KB bitmap is enough, against a kind byte in a 108 KB directory. That should pay
   for most of the extra work on the groups that exist.
3. Prediction at 64/1. Size: 4,528,985,455 B, unchanged to the byte. Time: A median 330 us (300 to 390), 0.78 x dense SIMDBP;
   C median 190 us (170 to 225), 0.73 x. That is up to about 25 % slower than `t56_fdir`, well inside the 1.10 x target.
4. What changes: one new file `src/access/readers/t56_bitmap.rs` and one line in `src/access/readers/mod.rs`. Fixed: the
   format file's bytes, thresholds and tests. If a helper is private, it may be made `pub(crate)`, nothing more.
   Layout of one level: 16-byte header (slots, number of occupied groups, payload bytes, 0), bitmap as u64 words, one u32
   rank per 8 words, one u32 base per 32 occupied groups, one u16 offset per occupied group, one kind byte per occupied
   group, payload, 32 zero bytes. A row without postings has only the header and the tail: check the count first.
   How each read finds its bytes:
   - All maxima: walk the superblock level's bitmap words; set bits come in rank order, so a running counter replaces the
     rank lookup. For each group: base[rank / 32] + offset[rank], in 2-byte units from the payload start, then decode it.
   - Superblock j: document group g = j x sb / 256. If g is the group already decoded, reuse it. Otherwise test bit g; if it is
     0, the group is empty. If it is 1, rank = stored rank of its 8-word span + set bits of the words before it in the span +
     set bits below g in its word; then base, offset, kind, and decode that one group. No other group is touched.
   Two traps:
   - The payload can start at an ODD byte (the kind bytes before it can be odd in number), so `as_words` from
     `src/access/timed.rs` would fail its assertion. Copy the packed bytes into an aligned [u16; 128] first, as
     `decode_group` does, and mention the copy in the report: its cost is part of this layout as stored.
   - The section starts depend on the header. Work them out once per term and query and keep them in the state, cleared by
     `reset`, for the document level; the maxima read works out its own.
   Follow `src/access/readers/t56_fdir.rs` for the rest, including how numbers are tallied, so that the two are comparable.
   Tests to add: a row with an odd and one with an even number of occupied groups that both contain packed groups; groups
   63, 64, 511, 512 and 513 occupied (word and rank-span edges); more than 32 occupied groups (second base).
5. Measurement and baseline: job `bs1_bench --format t56_bitmap --sb 64` (this repeats the size row of 20261216-02 as a check
   that nothing moved), then replay medians at A and C. Compare with `t56_fdir` (6.939 GB, 307 / 175 us) first, since only
   the directory differs, then dense SIMDBP (37.488 GB, 425 / 260 us) and `sb_containers` (3.456 GB, 695 / 468 us).
6. Success: `vs_simdbp` at most 1.10 at both A and C; it would then be the smallest timed layout inside the target so
   far, 35 % smaller than `t56_fdir`. Failure: above 1.10 at either, meaning rank lookups are dear and the Elias-Fano
   variant (next queue) is unlikely to do better. Stop: any change in total bytes, or a failing reader test.
7. Run time: 8 minutes expected (size step about 2, timing 1 to 3, building the rest), hard limit 24.

