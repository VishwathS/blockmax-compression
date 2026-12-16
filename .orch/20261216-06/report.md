id: 20261216-06
branch: exp/20261216-06
commit: 073bf88
format: bic_pfor32_sbd_dir

The format compresses sorted document IDs using binary interpolative coding.
It packs scores in groups of 32 and stores extra bits separately for exceptions.
Each frame records offsets and posting counts for direct access. Sampled offsets
help locate the maximum scores for superblocks.

The release gate passed `nice -n 10 cargo test --release --offline` with 234 passed, 0 failed and 1 ignored.
The job finished in 3 min 0 s with exit code 0. The benchmark took 174.0 s.

| Geometry | Total bytes | Bits per posting | Round trip |
|---|---:|---:|---|
| 32/1 | 2916895091 | 15.5469 | yes |
| 64/1 | 2808095860 | 14.9670 | yes |
| 128/1 | 2718507618 | 14.4895 | yes |

128/1 was smallest. All size savings came from superblock data.
Block data stayed at 2466938763 bytes across all three runs.
