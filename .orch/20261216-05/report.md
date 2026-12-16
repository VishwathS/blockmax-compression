id: 20261216-05
branch: exp/20261216-05
commit: 8764a1b
format: bic_pfor32_sbd

The format uses binary interpolative coding for positions in groups of 128.
Those positions identify occupied superblocks. Each chunk of 32 block values
stores the low bits together and records the positions and extra bits of
larger values separately. Each group of 32 superblock maxima uses the bit
width of its largest value.

The release test gate passed (`nice -n 10 cargo test --release --offline`).
The job exited with code 0 after 3 min 0 s. The benchmark measured 162.7 s
on bp_spladev3.

| Geometry | Total bytes | Bits per posting | Round trip |
|---|---:|---:|---|
| 32/1 | 2721760495 | 14.5069 | yes |
| 64/1 | 2614749344 | 13.9365 | yes |
| 128/1 | 2526618294 | 13.4668 | yes |

128/1 was smallest. All savings came from the superblock data.
Block data stayed at 2279086539 bytes across all three runs.
No round-trip failures or unfinished checks.
