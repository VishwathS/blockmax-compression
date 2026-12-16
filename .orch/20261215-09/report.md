id: 20261215-09
branch: exp/20261215-09
commit: 01eebe4
format: pef_vpack32

Both the posting list and the superblock maxima use partitioned Elias–Fano
to store positions. Each group of up to 32 values uses the bit width needed
by its largest value, with a minimum of one bit. Two widths fit in one byte.

The release test gate passed (`nice -n 10 cargo test --release --offline`).
Format tests covered chunk boundaries, width order, and comparisons of
encoded positions against PEF on random terms.

The job finished with exit code 0 in 3 min 0 s. The benchmark itself took
129.6 s for all 28,638 terms in bp_spladev3.

| Geometry | Total bytes | Bits per posting | Round trip |
|---|---:|---:|---|
| 32/1 | 3204883778 | 17.0819 | yes |
| 64/1 | 3019931527 | 16.0961 | yes |
| 128/1 | 2875228250 | 15.3248 | yes |

128/1 was smallest. All savings came from the superblock data, as the
block data stayed at 2520359237 bytes across all three runs. No open issues.
