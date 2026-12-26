OBJECTIONS 20261226-06
1. claim: sb_containers_res_simd (3.123 GB) meets the success bar and is a smaller fitting layout ("2.4 % smaller than nibbles, 10-13 % slower").
   objection: It is beaten on both axes by 20261226-04 from the same night. sb_containers_nibbles_implied is 3,085,265,915 B, 37.7 MB smaller, at 397.27 / 210.54 us against 435.67 / 236.57 us (about 9 % faster at A, 11 % at C). The report compares only with the older nibbles row. This layout should not be listed as a best or a candidate.
   would settle it: record it as dominated by implied; keep only the reader-versus-layout finding.
   severity: high
2. claim: 1.024 x at A is a clear pass.
   objection: The baseline is the stored 425.30 us from another build, not rerun here. The load during this job was higher than in the sibling jobs (2.81 falling to 2.19). p99 is 901.12 us at A against a dense SIMDBP p99 of 859 us (NOTEBOOK table, from an earlier build), so the tail is not shown to be within or better than the baseline. The median pass is likely robust to 6 % noise, but it is a median-only, lab-replay, 64/1-only pass.
   would settle it: dense SIMDBP and this reader in one session, with median and p99 for both.
   severity: low
3. claim: "round trip yes" and "replay hashes equal", so the new reader is correct.
   objection: The bytes and the bench decoder are those of SbContainersRes on purpose, so the size row and its round trip re-run old code and exercise nothing new. The new SIMD reader is checked on real data only by the counting-pass hash over kept query terms at 64/1, plus synthetic unit tests. The size row is not new compression evidence.
   would settle it: the timed reader against the decoder over every occupied superblock of every term.
   severity: low
4. claim: "at this size the scalar reader, not the layout, caused the miss."
   objection: Supported for the drop from 636.77 to 435.67 us on identical bytes. But the reader still differs from the suggested design (pdep placement for bitmaps, not compared), and it does not show what stored widths or residuals cost relative to implied: 06 reads documents in 344 us against 309 us for implied. So part of the layout cost remains.
   would settle it: state it as "most of the miss was the reader"; time res_simd and implied in one session.
   severity: low
