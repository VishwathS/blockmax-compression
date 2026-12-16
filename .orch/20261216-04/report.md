id: 20261216-04
branch: exp/20261216-04
commit: 8c37446
format: per_term_min

For each term, the encoder tries eight formats and keeps the one with the smallest combined block and superblock size. It stores both streams and prefixes the block stream with one byte identifying the format. The first candidate wins ties.

The release test gate (`nice -n 10 cargo test --release --offline`) passed. All four format tests passed, covering minimum size and round trips, ties, missing tags, and unknown tags.

The job finished with exit code 0 after 12 min 0 s. The benchmark measured 677.2 s for 28,638 terms on bp_spladev3.

| Geometry | Total bytes | Bits per posting | Round trip |
|---|---:|---:|---|
| 32/1 | 2768291900 | 14.7549 | yes |
| 64/1 | 2661626342 | 14.1863 | yes |
| 128/1 | 2573613928 | 13.7172 | yes |

From 32/1 to 128/1, block storage grew by 464,229 bytes while superblock storage shrank by 195,142,201 bytes. All geometries completed with zero round-trip failures. No work remains for this run.
