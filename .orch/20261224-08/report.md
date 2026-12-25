id: 20261224-08
branch: exp/20261224-08
commit: cfb76ad
format: sb_containers

Stores: for each occupied superblock, its documents as a one-byte-per-document array (fewer than S/8 documents) or
an S/8-byte bitmap, plus raw one-byte values. Superblock numbers, maxima and counts are kept separately, in chunks
of 256 superblocks with an 11-byte entry each. No bit-packing or compression of values.

Tests: unit-test gate PASS (1 stress test ignored by design). The five sb_containers tests pass: empty and single
postings; container thresholds and short last superblock; chunk sizes and empty chunks; random densities; hand-written
bytes. They check lengths, round trip, maxima with `blocks` emptied, and `read_superblock`.

Job: DONE, rc 0, 3 min 1 s total (benchmark 136.6 s); 28,638 terms, 1,500,950,638 postings.

| geometry | total bytes | block bytes | superblock bytes | bits/posting | round trip |
|---|---|---|---|---|---|
| 32/1 | 3,801,040,943 | 2,425,885,188 | 1,375,155,755 | 20.2594 | yes |
| 64/1 | 3,455,593,380 | 2,476,702,298 | 978,891,082 | 18.4182 | yes |
| 128/1 | 3,199,697,065 | 2,517,665,597 | 682,031,468 | 17.0542 | yes |

Against the task's prediction: block bytes match all three numbers exactly. Superblock bytes (1,375 / 979 / 682 MB)
are inside the predicted ranges, a little under the point estimates (1,415 / 1,016 / 715 MB).

At 64/1, from earlier runs' summaries:
- `t56_bitmap` 4,528,985,455 B: this format is 23.7 % smaller, so the success bar (at most 4.076 GB) is met.
- `bic_pfor32_sbd_res_dir` 2,726,484,668 B: this format is 26.7 % larger.
- `simdbp` (dense) 37,488,350,432 B: this format is about 10.8 times smaller.

Abilities: one superblock can be fetched without decoding other postings; all maxima of a term are read from the
superblock level alone. Read cost was not measured (bytes only).

Worth knowing:
- Fetching one superblock reads every count byte of its chunk (up to 256), not only those before it, because the
  values start after all the containers. The task text said "at most 255".
- `read_superblock` also expands the chunk's superblock numbers into a new list on each call. It is a correctness
  helper, not a speed-ready reader.
