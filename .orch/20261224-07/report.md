id: 20261224-07
branch: exp/20261224-07
commit: 05f3053
format: alt_dense_packed_sparse

Stores (in the style of the preprint's alternating dense/sparse layout, not a reproduction): a table of 65,536-slot regions.
Dense stretches are plain bytes, one per slot. The other (sparse) postings are slot gaps and values, bit-packed in chunks of
32 at each chunk's largest width. Same layout for blocks and superblocks. The dense/sparse split uses a fixed price of
2 bytes per sparse posting (baseline: 3), so it is a rule of thumb, not an exact minimum.

Tests: unit-test gate PASS (261 passed, 0 failed, 1 ignored), including the 8 new tests for this format.
Job: DONE, rc 0, 3 min 0 s (benchmark itself 127.8 s); 28,638 terms, 1,500,950,638 postings.

Measured (summary.json):
| geometry | total bytes | block bytes | superblock bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 3,500,903,961 | 2,741,245,247 | 759,658,714 | 18.6597 | yes |
| 64/1 | 3,298,530,428 | 2,741,245,247 | 557,285,181 | 17.5810 | yes |
| 128/1 | 3,137,371,451 | 2,741,245,247 | 396,126,204 | 16.7220 | yes |

Against alt_dense_sparse (20261224-05):
- Blocks, same at every S: -923,197,141 B (-25.2 %).
- Superblocks at 32 / 64 / 128: -246.1 / -163.4 / -101.8 MB.
- Total at 64/1: -1,086,549,291 B (-24.8 %).

Against other rows in results.tsv at 64/1:
- pef (3,152,205,848): +146.3 MB (+4.6 %); blocks +100.8 MB, superblocks +45.5 MB. This format is still larger.
- simdbp, dense (37,488,350,432): about 11.4 times smaller.
- bic_pfor32_sbd_res (2,533,138,152): +765.4 MB (1.30 x).

Against the prediction: blocks 2,741 MB (predicted about 2,850, range 2,600-3,150), total at 64/1 3.30 GB (predicted
about 3.41, range 3.1-3.8). Superblocks 760 / 557 / 396 MB (predicted about 780 / 560 / 390). All consistent.
The 10 % block saving that would make compression worthwhile was met; blocks did not get below pef's 2,640 MB.

Limits and unfinished:
- Packing and split price changed together, so the saving cannot be divided between them.
- The number of sparse postings and their actual cost in bits were not measured on the full data.
- Read cost is not measured. A read walks stretch headers and decodes gaps from the region's start (this decoder unpacks
  the whole region), so it should cost more than in the baseline.
- Size only; no patched chunks, finer directory or second price were tried. Term dictionary is excluded from the bytes.
