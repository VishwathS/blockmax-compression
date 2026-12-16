id: 20261215-06
branch: exp/20261215-06
commit: f2c9793
format: pef

PEF stores document positions and their values in one list and nonempty superblock positions and their maximum values in another. Both lists compress positions with Partitioned Elias-Fano and store each value in one byte.

The release test gate (`cargo test --release --offline`) passed with 200 tests passed, 0 failed and 1 ignored.
The job completed with exit code 0 in 3 min 0 s. The benchmark itself took 128.6 s on bp_spladev3.

| Geometry | Total bytes | Bits per posting | Round trip |
|---|---:|---:|---|
| 32/1 | 3344599022 | 17.8266 | yes |
| 64/1 | 3152205848 | 16.8011 | yes |
| 128/1 | 3002384276 | 16.0026 | yes |

128/1 was smallest. All savings came from the superblock list. The block list stayed at 2640424361 bytes across all three geometries. No unfinished work was identified.
