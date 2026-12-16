id: 20261216-07
branch: exp/20261216-07
commit: 0a79558
format: bic_pfor32_sbd_res

The format compresses sorted document IDs in groups of 128 using binary
interpolative coding. The IDs reveal which superblocks contain postings.
It packs each occupied superblock's maximum and stores the difference
between that maximum and each posting value in groups of 32, with extra
bits for exceptions.

The orchestrator's `nice -n 10 cargo test --release --offline` gate passed.
The job finished in 4 min 0 s with exit code 0. The benchmark took 198.8 s.

| Geometry | Total bytes | Bits per posting | Round trip |
| --- | ---: | ---: | --- |
| 32/1 | 2568711311 | 13.6911 | yes |
| 64/1 | 2533138152 | 13.5015 | yes |
| 128/1 | 2500637523 | 13.3283 | yes |

Larger superblocks increased block bytes, but savings on superblock maxima
more than offset that increase. Geometry 128/1 had the smallest total.
All three runs completed with zero round-trip failures.
