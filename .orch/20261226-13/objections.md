OBJECTIONS 20261226-13
1. claim: per-term choice saves little because the candidates' positions coding (lists or bitmaps against packed gaps) rarely differs in the winner's favour, so one layout is right for nearly all bytes.
   objection: the job did not count tags, and the net saving alone cannot show this. results.tsv does show more than the report says. At 64/1, superblocks= is 957,480,245 against 978,891,082 for the containers, and blocks= is 2,124,692,316 against 2,106,374,833. pfor128_skip's superblock level (631,019,080) is exactly the containers' level minus the 347,872,002 count bytes. So the pfor terms hold about 21.4 million occupied superblocks (about 6 %, assuming the tags are the only other difference). They save those count bytes and pay 18.3 MB more in the document level. The 3.1 MB is the small net of two larger terms, not evidence that pfor almost never wins or that packed gaps code positions better.
   would settle it: count terms, postings, superblocks and bytes per tag, plus the distribution of per-term margins.
   severity: high
2. claim: "choosing per term is closed for this pair".
   objection: the result holds only for these two byte layouts, chosen per whole term with both levels together. pfor's wins appear to rest on the containers' raw 1-byte counts (item 1). The notebook's next step (43a) is to shrink exactly those counts, which would change the pair and probably remove most of the 3 MB. A choice per level or per chunk was not tested. The claim should read "whole-term choice between these two formats saves 0.10 %".
   would settle it: reword it that way, and do not extend it to per-level choice or to later container formats.
   severity: medium
3. claim: both replay times are within +10 % (0.996 x and 0.833 x).
   objection: this is true but buys nothing. Against the containers alone it is 423.79 vs 397.27 us at A and 216.78 vs 210.54 us at C, for 3.1 MB (0.10 %). Superblock reads rose from 309.04 to 336.95 us while maxima stayed level (87.18 vs 85.73). The baseline is from another build, within or near the 6 % drift, so neither "6.7 % slower" nor its cause is established. It is not a candidate. It is also 254 MB larger than mask_tree_nibbles from the same night, although that one does not fit at A.
   would settle it: a same-session timing, only if the row is ever used for a speed claim. Otherwise record it as a dominated, negative result.
   severity: low
4. claim: the winner changes at 23 to 25 postings (density 1/8) and at 48 (1/64), and at densities 1/2, 1/256 and 1/1024 the containers win.
   objection: these come from uniform random gaps with random values. The unit test asserts only that the change lies between 16 and 64. BP-ordered lists are clustered, so these thresholds say nothing about which real terms chose pfor. The report labels them synthetic, and they should stay out of any finding.
   would settle it: the per-tag counts by list length on the real data.
   severity: low
