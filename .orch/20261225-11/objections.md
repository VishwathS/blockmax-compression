OBJECTIONS 20261225-11
1. claim: t56_bitmap is about 16 % (A) and 11 % (C) slower than t56_fdir, the price of the compact directory.
   objection: t56_fdir was not rerun; 307/175 us comes from another build, and SIM2.md has 301/170. The maxima times show the drift: t56_bitmap reads 95.02 us, the unchanged t56_fdir maxima code read 94.21 us tonight (inside 20261225-10), and SIM2.md had 87. So the maxima difference is probably nil. The superblock reads (262.27 against 213 us, about +23 %) may carry the real cost, but that too is a cross-session figure.
   would settle it: t56_fdir and t56_bitmap timed back to back from one binary, with the maxima and document parts side by side.
   severity: medium
2. claim: The slowdown is the cost of finding a group through bitmap and rank; empty groups are cheap because one bit test suffices.
   objection: The mechanism was not isolated. The timed reader also copies every packed group into an aligned array with a two-byte loop (unpack() in readers/t56_bitmap.rs), while t56_fdir unpacks in place. The report says this cost was not measured. So the difference mixes directory design with a padding accident of the stored bytes and with reader quality. The hypothesis about empty groups has no measurement at all.
   would settle it: A variant timing without the copy (aligned payload or unaligned load), or a count of packed against pair against empty reads with their costs.
   severity: medium
3. claim: Inside the target at A (0.840 x) and C (0.749 x).
   objection: The pass survives the SIMDBP spread in answers.rs (357.40/413.6 = 0.86), but only as a lab replay of kept terms at 64/1 on one collection and order. It is 4.529 GB, 876.5 MB (+24 %) more than t56sb_containers, for 108 us (A) and 51 us (C). It is also not under 4 GB. The time must not be quoted without that size.
   would settle it: Report the pair together; end-to-end search before any latency claim.
   severity: low
4. claim: 4.529 GB is what a compact directory over T56 groups costs.
   objection: The superblock level (753.7 MB) stores its own bitmap and offsets although occupancy follows from the document level (NOTEBOOK catalogue entry). Its size is also only 12.3 MB below t56_fdir's superblock level (766.0 MB), so nearly all the saving is at the document level. The figure is an upper bound for the design, and the size itself is not new (20261216-02); only the timing is.
   would settle it: Record it as "timing added to an existing size row", with the redundancy noted.
   severity: low
