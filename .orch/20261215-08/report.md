id: 20261215-08
branch: exp/20261215-08
commit: e186663
format: simdbp

The format stores one impact per document and a separate row of maximum impacts per superblock. Each group of 256 values uses the bit width needed for its largest value.

The `cargo test --release --offline` gate passed, including fixed and randomized SIMDBP round trips.
The job finished with exit code 0 after 5 min 1 s. The benchmark measured 273.8 s on bp_spladev3.

| Geometry | Total bytes | Bits per posting | Round trip |
|---|---:|---:|---|
| 32/1 | 39189772416 | 208.8797 | Yes |
| 64/1 | 37488350432 | 199.8112 | Yes |
| 128/1 | 36440123264 | 194.2242 | Yes |

The document row stayed at 35033663968 bytes across all three geometries. Smaller superblock rows accounted for all savings at larger superblock sizes. No round trips failed and no work remains for this run.
