id: 20261216-03
branch: exp/20261216-03
commit: 8b5487d
format: bic_vpack32_sbd

The format encodes positions in skippable blocks of up to 128 postings using binary interpolative coding.
The decoder infers which superblocks are occupied from those positions.
Posting values and occupied superblock maxima are each packed in groups of up to 32.

The orchestrator's `nice -n 10 cargo test --release --offline` gate passed with 224 tests passed, 0 failed and 1 ignored.
The job finished in 3 min 0 s with exit code 0. The benchmark itself took 153.2 s on bp_spladev3.

| Geometry | Total bytes | Bits per posting | Round trip |
|---|---:|---:|---|
| 32/1 | 2768786378 | 14.7575 | yes |
| 64/1 | 2661775227 | 14.1871 | yes |
| 128/1 | 2573644177 | 13.7174 | yes |

128/1 was smallest. All savings came from superblock storage because block storage stayed at 2326112422 bytes across all three geometries.
No benchmark failures or unfinished runs.
