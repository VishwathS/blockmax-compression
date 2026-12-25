OBJECTIONS 20261225-03
1. claim: t56_fdir is the measured comparison closest to Parker's hybrid at block size 1 (6.939 GB at 64/1).
   objection: It is our reading of a 128/8 directory, with our T56 threshold, not checked against his code. It spends 100 bytes per 32 groups even when empty, with only about 18 % of document groups occupied. The notebook says his own estimate for 64/1 is about 5.5 to 6 GB, below this row, so his assumed layout is probably different. Using this row as "Parker's baseline" would inflate our advantage: 2,533,138,152 / 6,938,570,680 = 0.365x, against 0.56x versus our own t56_bitmap.
   would settle it: Parker's layout for the 5.5 to 6 GB figure (morning question 9), or a byte cross-check of a few terms against his code. Until then, label the row "T56 + fdir, our reconstruction" and do not lead with it.
   severity: high
2. claim: Byte-exact agreement with the size model confirms the layout.
   objection: The model (examples/bs1.rs:183-195, 48 + 100 per 32 groups plus payload) and the encoder were both written from the same description. The match shows the encoder implements that model and counts what it predicts. It does not show the model matches Parker's format. The match also carries no new information about size, which was already known exactly.
   would settle it: The same check against his code as in item 1.
   severity: medium
3. claim: The existing ratio "against the T56 + fdir hybrid model at 64/1 (6.939 GB) the 64/1 best is 0.449x" (NOTEBOOK current best), now that the row is measured.
   objection: 0.449 x 6.939 is about 3.12 GB, an old best. With the current 64/1 best of 2,533,138,152 B the ratio is 0.365x. The "(model)" label also needs updating.
   would settle it: Correct the line in NOTEBOOK.md.
   severity: low
4. claim: A reference row for the current best 128/8 layout at block size 1.
   objection: Only size and full-row round trip were checked. The decoder walks every record, and there is no single-group read function. So neither its access property nor the 128/8 latency result (A +0.79 %) carries over to this geometry.
   would settle it: No speed or "searchable at block size 1" wording for this row, or a single-group read checked on real terms.
   severity: low
