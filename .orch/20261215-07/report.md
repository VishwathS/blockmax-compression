id: 20261215-07
branch: exp/20261215-07
commit: 0471966
format: sb_high_nibble

The format uses partitioned Elias–Fano to encode positions and stores each nonempty superblock’s full maximum score. It packs the low four bits of every score and uses the maximum’s high four bits as the prediction. A flag marks each mismatch, and only mismatches need explicit high bits.

The orchestrator’s `nice -n 10 cargo test --release --offline` gate passed with zero failures and one ignored test.
The job finished successfully in 3 min 0 s (exit code 0). The benchmark measured 157.5 s on bp_spladev3.

| Geometry | Total bytes | Bits per posting | Round trip |
|---|---:|---:|---|
| 32/1 | 3239309726 | 17.2654 | yes |
| 64/1 | 3113918739 | 16.5970 | yes |
| 128/1 | 3020765762 | 16.1005 | yes |

Larger superblocks increased block storage, but savings in superblock storage outweighed that increase at both steps. The smallest total was at 128/1. All planned runs completed.
