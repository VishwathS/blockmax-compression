OBJECTIONS 20261225-01
1. claim: 155.3 MB (0.828 bits per posting) is the cost of replacing interpolative coding with "OptPFD" positions.
   objection: It is the cost of this lab container. src/lab/optpfd.rs spends a u32 header per block (only b and the exception count are used), pads the low bits to u32 words and word-aligns the Simple16 exceptions. The block also keeps the two varints. Over about 11.74 M blocks, 2 spare header bytes plus about 2 bytes of low-bit padding would be some 47 MB, nearly a third of the gap (estimated, arithmetic). It is also not shown to be byte-equivalent to PISA's block_optpfor, which the step back named.
   would settle it: Header, padding, low-bit and exception byte counters, or the words "upper bound for this OptPFD layout" in the entry.
   severity: medium
2. claim: OptPFD comes in under the 190 MB "interesting" limit, so it is no worse than lab partitioned Elias-Fano (about 5.87 vs 6.07 bits).
   objection: Both figures rest on the "5.04 bits" for BIC, which was obtained by subtraction, and no PEF-positions row with patched values exists. Using measured rows, pef_vpack32_sbd blocks are about 2,520 MB. Applying the 47.0 MB patching gain gives about 2,473 MB against 2,434 MB here, a margin of only about 39 MB or 0.2 bits (estimated, assumes the gains add). Most of the headline "467.5 / 382.1 / 320.4 MB smaller than pef" comes from values and derived superblock positions, not from OptPFD.
   would settle it: A pef positions + pfor32 values row, or drop the pef totals from any statement about the position codec.
   severity: medium
3. claim: This prices a position coder that search might afford (task question: a "simpler", faster codec).
   objection: No read cost was measured (decode_proxy_ns NA). The decoder is scalar bit extraction plus Simple16 and a patch loop. Superblock positions are still derived, so reading a term's superblock maxima still decodes all of its positions. There is no directory. The 505.7 s wall time against 162.7 s says nothing either way, since it includes an encoder that tries every width.
   would settle it: A decode measurement on the same terms for BIC and this layout. Until then, no "fast" or "searchable" wording.
   severity: medium
4. claim: The 0.83 bit penalty, as a general price for a block codec over BIC.
   objection: It holds for bp_spladev3 in BP order only. BP's dense runs are what BIC codes at near 0 bits, and one width per 128 gaps cannot. The gap could be quite different in shuffled order or on another dataset.
   would settle it: The same pair of formats on shuffled order, or state "BP order only".
   severity: low

