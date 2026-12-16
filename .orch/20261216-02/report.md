id: 20261216-02
branch: exp/20261216-02
commit: b0bd031
format: t56_bitmap

The format stores postings and superblock maxima separately in groups of 256 positions.
A bitmap marks nonempty groups. Sampled counts and offsets locate each group's data.
A group uses up to 56 position/value pairs when that saves space. Otherwise it uses SIMDBP to pack all 256 values.

The `cargo test --release --offline` gate passed with zero failures.
The job finished in 2 min 0 s with exit code 0. The benchmark took 95.7 s on bp_spladev3.

| Geometry | Total bytes | Bits per posting | Round trip |
|---|---:|---:|---|
| 32/1 | 4809821309 | 25.6361 | yes |
| 64/1 | 4528985455 | 24.1393 | yes |
| 128/1 | 4304809601 | 22.9444 | yes |

128/1 was smallest. All savings came from superblock storage. Block storage stayed at 3775299860 bytes across all three runs.
No unexpected failures or unfinished work.
