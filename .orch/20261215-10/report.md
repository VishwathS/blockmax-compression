id: 20261215-10
branch: exp/20261215-10
commit: a7cbf28
format: pef_vpack32_sbd

The block stream stores sorted document positions using partitioned Elias–Fano
and packs posting values in groups of 32. The superblock stream stores only
the maximum value for each occupied superblock, also packed in groups of 32.
The decoder recovers occupied superblock IDs from the document positions.

The unit-test gate passed (`cargo test --release --offline`).
The job finished with exit code 0 after 3 min 0 s. The benchmark took 141.3 s.

| Geometry | Total bytes | Bits per posting | Round trip |
|---|---:|---:|---|
| 32/1 | 2963033193 | 15.7928 | yes |
| 64/1 | 2856022042 | 15.2225 | yes |
| 128/1 | 2767890992 | 14.7527 | yes |

128/1 was smallest. All savings came from the superblock stream.
The block stream stayed at 2520359237 bytes across all three geometries.
No round-trip failures or unfinished runs.
