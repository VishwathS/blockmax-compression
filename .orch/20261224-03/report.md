id: 20261224-03
branch: exp/20261224-03
commit: 313ad7e
format: bic_pfor32_sbd_res_dir

### What it stores
- The `bic_pfor32_sbd_res` streams, unchanged: document positions in binary interpolative coding (frames of 128 postings), each value as (superblock maximum - value) in patched chunks of 32, and the superblock maxima.
- Appended, with the same layout as `bic_pfor32_sbd_dir`: 16 bytes per frame (last document, frame byte offset, value chunk bit offset, count of earlier occupied superblocks); on the superblock level, sampled u32 offsets every 8 maxima chunks and the count m.
- `read_superblock(docs, sb, enc, j)` returns one superblock's maximum and postings through the directory, decoding at most two position frames; (0, empty) if the superblock is empty.

### Tests and job
- Unit-test gate: PASS (241 passed, 0 failed, 1 ignored).
- New tests `boundaries`, `random_postings`, `corrupt_directory` pass at S = 32, 64, 128. The `bic_pfor32_sbd_dir` tests, including `directory_bytes_are_pinned`, still pass.
- Job: DONE, rc 0, 4 min 0 s (bs1_bench wall 234.2 s); 28,638 terms, 1,500,950,638 postings.

### Measured rows (summary.json)
| geometry | total bytes | bits/posting | block bytes | superblock bytes | round trip |
|---|---|---|---|---|---|
| 32/1 | 2,763,845,907 | 14.7312 | 2,313,889,579 | 449,956,328 | yes |
| 64/1 | 2,726,484,668 | 14.5320 | 2,385,327,571 | 341,157,097 | yes |
| 128/1 | 2,692,526,847 | 14.3510 | 2,440,957,992 | 251,568,855 | yes |

### Against the prediction and earlier rows (results.tsv)
- Totals, block bytes and superblock bytes all equal the prediction to the byte.
- Directory cost over `bic_pfor32_sbd_res` (20261216-07), block level: +187,852,224 B at every S.
- Superblock level: +7,282,372 / +5,494,292 / +4,037,100 B at S = 32 / 64 / 128.
- Smaller than `bic_pfor32_sbd_dir` (same directory, plain values) by 153,049,184 / 81,611,192 / 25,980,771 B.
- Smaller than `t56_bitmap` by 2,045,975,402 / 1,802,500,787 / 1,612,282,754 B.
- Dense `simdbp` is 14.2 / 13.7 / 13.5 times as large.

### Surprises and unfinished
- No surprises in the sizes.
- Size only: read cost is not measured.
- `read_superblock` is checked by unit tests on small and synthetic lists, not on the full data (the benchmark's round trip uses the whole-term decode).
- `read_superblock` does not validate the directory; the corruption tests cover only the whole-level decodes.
