id: 20261216-01
branch: exp/20261216-01
commit: ce14faa
format: pef_vpack32_sbd_res

Partitioned Elias–Fano stores posting positions, which identify occupied superblocks.
The format stores each occupied superblock’s maximum impact and how far each
posting’s impact falls below that maximum. It packs both streams in groups
of 32. An all-zero group of differences needs only its width marker.

The release test gate (nice -n 10 cargo test --release --offline) passed with
zero failures and one ignored test. All four format tests passed, covering
chunk boundaries, zero widths, decoding with stored maxima, and random terms.

The job finished in 4 min 0 s with exit code 0. The benchmark measured
181.9 s across 1,500,950,638 postings in bp_spladev3.

| Geometry | Total bytes | Bits per posting | Round trip |
|---|---:|---:|---|
| 32/1 | 2894962067 | 15.4300 | yes |
| 64/1 | 2814155674 | 14.9993 | yes |
| 128/1 | 2749070905 | 14.6524 | yes |

128/1 was smallest. From 32/1 to 128/1, block storage grew by about 49 MB,
but superblock storage fell by about 195 MB. All three runs completed.
