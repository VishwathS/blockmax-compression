# Code map: how block maxes are stored and read in hierarchical_pruning

Repo commit `fa0ede5`. All paths are relative to `~/hierarchical_pruning`.
Throughout, "AVX-512 build" means compiled with `target-cpu=native` on our i7-11800H.

Running example (from the README, `README.md:42-44`):
`ciff2bmp --bsize 128 8 --compress-range simdbp --quant 4`, MS MARCO with 8,841,823 docs.

| level | what | entries per term |
|---|---|---|
| 0 | superblock maxes (128 docs) | ceil(8,841,823/128) = 69,077 |
| 1 | block maxes (8 docs) | ceil(8,841,823/8) = 1,105,228 |

Each superblock holds `stride = bsize[0]/bsize[1] = 16` blocks (`src/search.rs:1333`).

---

## 1. `src/index/posting_list.rs`: the storage types

- **`BlockData`** (`posting_list.rs:9-13`): one term's maxes at one level. It is one of:
  - `Raw(Vec<u8>)`: dense, one byte per block, including zeros.
  - `Compressed(Vec<CompressedBlock>)`: the "Superblock" format. Each
    `CompressedBlock` (`:22-24`) holds `Vec<(usize, u8)>` (offset, max) pairs for the
    **non-zero** entries of a 256-entry chunk (built in `inverted_index.rs:282-298`).
    Note: `(usize, u8)` takes **16 bytes** in memory because of padding (8 + 1 rounded
    up to 8-byte alignment). On disk, bincode writes the usize as 8 bytes, so 9 bytes
    per non-zero.
  - `SIMDBP(Vec<u16>)`: the bit-packed format described in section 3.
  - The default is an empty `Raw` (`:15-19`).
- **`PostingList`** (`:27-30`):
  - `range_maxes: Vec<BlockData>`: one entry per level, in the order of `bsize`. The
    builder sorts bsize largest-first (`src/ciff/mod.rs:444-447`), so `[0]` = superblocks
    and `[1]` = blocks.
  - `kth_score: Vec<u8>`: the term's 10th/100th/1000th-largest impact plus a padding 0
    (`inverted_index.rs:164-170`). Used to seed the search threshold (`search.rs:181-207`).
  - No doc IDs or postings are stored here. This struct only holds upper bounds.
- **`align_block_data`** (`:58-101`) copies every `Raw`/`SIMDBP` vector into a
  64-byte-aligned buffer, so SIMD loads line up with cache lines. `Compressed` is skipped.
  - Possible issue: `aligned_vec_u16` (`:122-140`) allocates with 64-byte alignment
    but turns the memory into a `Vec<u16>`, which later frees it as if it were 2-byte
    aligned. Rust's rules call that undefined behavior. It works in practice with
    mimalloc. Ask Parker before relying on it.
- **`range_max_scores_iter` / `range_max_scores`** (`:199-235`) wrap each level in a
  borrowed `RangeMaxScore` enum. That is how the search code gets `&[u8]` / `&[u16]` /
  `&[CompressedBlock]` slices.

## 2. `src/index/inverted_index.rs`: computing block maxes (`insert_term_streaming`, `:138-172`)

For one term (`postings` = list of `(docid, score)`):
1. Loop over levels (`for b in self.bsize`, `:146`). `blocks_num = ceil(num_docs / b)`
   (`:148`). Every term has the same length at a level, so the length never needs to be
   stored per term.
2. Start a zeroed `Vec<u8>` (`:149`). For each posting, block index = `docid / b`, and
   keep the max (`:150-157`).
3. **Quant shift** (`:156`): `score as u8 >> self.quant`. Rust parses this as
   `(score as u8) >> quant`, because `as` binds tighter than `>>`. So:
   - `score as u8` keeps only the low 8 bits of the u32. The README (`README.md:35`)
     requires CIFF impacts to already be 8-bit, so nothing should be lost.
   - With `--quant 4`, values become 0..=15, which fits in 4 bits.
   - `quant` defaults to 8 (`bin/ciff2bmp.rs:24`, `inverted_index.rs:63`). There is a
     special branch for `quant == 8` (`:151-154`). See question 2 at the end.
   - The max is taken over shifted values. Because `>>` preserves order, this equals
     shifting the true max.
4. Encode the level (`:158-162`): `Superblock` → `compress` (`:282`), `SIMDBP` →
   `compress_simdbp` (`:300-303`, which widens u8 to u16 and then calls section 3's
   `compress`), `Raw` → store the `Vec<u8>` as is.
5. The query side shifts the threshold the same way so the two compare on the same
   scale: `search.rs:187-207` (initial threshold uses `kth >> quant`) and
   `search.rs:352-363` (early stopping uses `topk.threshold() >> quant`). Both have a
   `quant >= 8` branch that skips the shift.
- `:174-240` is the `asc_ablation` variant (feature flag). It also stores f16 per-segment
  averages as an extra `BlockData` per level. It's not the main path.
- `build_streamed` (`:244-269`) prints "Size of posting list" counting only Raw
  (1 B/entry) and SIMDBP (2 B/u16). `Compressed` is counted as 0.

## 3. `src/index/compress_simdbp.rs`: the SIMDBP format

### Constants chosen at compile time (`:157-199`)
| build | `BLOCK_SIZE` (values per group) | `STRIDE` (u16s per register) |
|---|---|---|
| AVX-512 (**ours**) | 512 | 32 |
| AVX2 | 256 | 16 |
| SSE2 | 128 | 8 |

`BLOCK_SIZE = 16 × STRIDE` in every case, and `METABLOCK_HEADER = BLOCK_SIZE/4` u16s
(`:203`). Naming warning: Parker's code calls a group a "block", which clashes with
"block" as in block max. These notes say **group** for a SIMDBP chunk.

### Layout produced by `compress` (`:205-321`)
```
[ header 0 | header 1 | ... | header M-1 ][ group 0 data ][ group 1 data ] ... [ group G-1 data ]
  each header = BLOCK_SIZE/4 u16s           each group = STRIDE × width_g u16s (0 if width 0)
```
- G = `n_blocks = ceil(n / BLOCK_SIZE)` groups. M = `n_metablocks = ceil(G / BLOCK_SIZE)`.
  So one **metablock** = BLOCK_SIZE groups, and its header stores those groups' widths.
- **All headers come first**, before any data (`write_i` starts at
  `n_metablocks * METABLOCK_HEADER`, `:213`). The scalar `transcode` writes the same
  layout (`:133-151`).
- For each group: `width = maxbits(group)` (`:215`), 0..=8 bits (`bits_needed`,
  `:489-501`). Width 0 writes **nothing**, so all-zero groups are free apart from 4 header
  bits. Otherwise `pack_<width>` writes exactly `STRIDE * width` u16s (`:217-253`).
- **Headers** (`:302-317`): the per-group widths are themselves bit-packed with
  `pack_4`, the same SIMD packer at width 4. BLOCK_SIZE widths × 4 bits = BLOCK_SIZE/4 u16s.
- `output.resize(write_i, 0)` (`:319`) trims the buffer to exactly what was written.
  `pad_amount` (`:207`) only over-allocates a scratch buffer beforehand. It equals a full
  BLOCK_SIZE when `n` is already a multiple of BLOCK_SIZE, which is harmless.

### Last partial group and last metablock (padding)
- **Last group** (`:256-300`): copied into a zeroed `BLOCK_SIZE` buffer
  (`padded_input`), then packed like the others. Zeros never raise the max, so the
  padding doesn't change the width. It does cost `width × (BLOCK_SIZE − leftover)` bits
  of stored zeros.
- **Last metablock header** (`:309-317`): the widths for groups that don't exist are
  zero-padded to BLOCK_SIZE before `pack_4`, so every header is full size.
- The format doesn't store `n`. The reader must already know it, which is why
  `Decompressor::new(n)` takes it (`search.rs:69,73`).

### Layout inside a group (`:5-35`, `pack_scalar`)
- There are STRIDE "lanes". Lane `i` holds the 16 elements `i, i+STRIDE, i+2·STRIDE, …,
  i+15·STRIDE`, packed one after another at `width` bits each, spread over `width`
  u16 words. Word `w` of lane `i` sits at `output[w*STRIDE + i]`.
- So one SIMD load (STRIDE consecutive u16s) grabs word `w` of **every lane at once**,
  and SIMD shifts/masks unpack 16 output registers. Which elements end up in which
  register is question 1.
- The comments at `:8` and `:11-15` describe this layout differently (also question 1).

### `Decompressor` (`:323-483`): how random access finds group i
- State (`:324-330`): `n`, `offsets` (one width per group, unpacked from the headers),
  `accumulated_offsets` (prefix sum), a `decompressed_buffer` of BLOCK_SIZE u16s, and
  `current_block` (which group is cached).
- **`init(compressed)`** (`:348-366`), run once per term per query:
  1. Unpack every metablock header with `unpack_4` into `offsets` (`:351-357`).
  2. `accumulated_offsets[0] = n_metablocks * 4` (`:361`). This counts in units of STRIDE
     u16s, and each header is `BLOCK_SIZE/4 = 4·STRIDE` u16s.
  3. `accumulated_offsets[i+1] = accumulated_offsets[i] + width[i]` (`:362-365`). This
     works because group i occupies `STRIDE × width[i]` u16s, i.e. `width[i]` units.
- **Finding group i afterwards** is O(1): data starts at
  `accumulated_offsets[i] * STRIDE` u16s, length `STRIDE × offsets[i]`, and the width is
  `offsets[i]`. The 4-bit headers make the widths compact. But "random access" here means
  "after an O(G) init, then O(1) per group", not "decode the header on demand". How
  much work that init is for a real query is question 3.
- **`decompress_block(compressed, idx)`** (`:432-482`): group = `idx / BLOCK_SIZE`. If
  that's the cached group, it returns the buffer immediately (`:435-437`). Otherwise it
  unpacks the **whole group** (BLOCK_SIZE values) into the buffer. Returns `&[u16]` of
  length BLOCK_SIZE, and the caller indexes it with `idx % BLOCK_SIZE`.
- **`decompress_register(compressed, idx)`** (`:380-430`): **AVX2 build only**
  (`#[cfg(all(avx2, not(avx512f)))]`, `:382`). Unpacks just the one 16-value register
  that holds `idx` (`stride_offset = (idx % 256) / 16`, `:386`) and returns a `__m256i`.
  **It doesn't exist in our AVX-512 build.**
- **`prefetch(compressed, idx)`** (`:368-378`): prefetches the first cache line of the
  group containing `idx`. A group with width `b` spans `b` cache lines on AVX-512
  (32·b u16 = 64·b bytes), so only the first one gets prefetched.
- **`init` does not reset `current_block`** (found in stage 5, P1 in
  `notes/design_decisions.md`). Reproduced with his public API in all three builds
  (`notes/simdbp_oracle_probes.txt`): after `init(B)` on a decompressor whose cached
  group g came from row A, `decompress_block(B, g·BLOCK_SIZE)` returns row A's values.
  Search reuses its 1000 preallocated decompressors across queries (below). Whether
  this changes any search result was NOT tested (no index here).

## 4. `src/query/live_block.rs`: call sites and access granularity

Search keeps 1000 preallocated `Decompressor`s per level (`search.rs:65-74`), one per
query term, created with the level's length. Nothing is allocated per query.

| call site | function | used by | what it decodes | granularity needed |
|---|---|---|---|---|
| `live_block.rs:133` | `init` | `compute_upper_bounds_simdbp` | all headers | whole term |
| `live_block.rs:136` | `decompress_block` | same (level 0, `search.rs:1272`) | every group in order | **full sequential scan**: all 69,077 superblock maxes, BLOCK_SIZE at a time |
| `live_block.rs:150` | `decompress_block` | same, last group | last group | tail of the vector, scalar loop `:151-154` |
| `live_block.rs:1232` | `init` | `unified_simdbp_for_safe` | all headers | whole term |
| `live_block.rs:1258` | `prefetch` | same | first line of a group 2 filter entries ahead | group |
| `live_block.rs:1261` | `decompress_block` | same (level 1, `search.rs:1347`) | the group containing superblock `fi` | **needs 16/32/64 consecutive block maxes** (`stride` = 16 in the example), but decodes the whole 512-value group. The filter is sorted (`search.rs:1329`), so neighbors reuse the cached group. One group covers 512/16 = 32 superblocks. |
| `live_block.rs:1334` | `decompress_block` | same, leftover tail | per index past the last full stride | single values, `range[idx % BLOCK_SIZE]` (`:1336`) |
| `live_block.rs:701-725` | `new`/`init`/`decompress_block` | `compute_asc_simdbp_intrinsic` (asc ablation, `search.rs:1127`) | steps of 32 values, a **fresh** Decompressor per term (twice: main loop + leftovers) | 32 consecutive |
| `live_block.rs:1071` | `init` | `unified_simdbp` | all headers | whole term |
| `live_block.rs:1091-1093` | `prefetch` + `decompress_register` | same, leftover tail | 16 values per call | one register (16) |
| `live_block.rs:1115-1150` | `prefetch` + `decompress_register` ×1/2/4 | same, main loop | 1, 2 or 4 registers for stride 16/32/64 | **exactly** the 16/32/64 values needed |

Notes:
- `unified_simdbp` (`:1045`), the only user of `decompress_register`, is AVX2-only
  **and isn't called anywhere** (a grep of all `.rs` files finds only its definition).
  So in practice every SIMDBP query, on any machine, goes through `decompress_block`.
  The comment at `:1217` ("decodes more data but faster for safe search") suggests the
  register version was tried and the full-group version won.
  (Stage 5: the oracle found that `decompress_register` returns a wrong register for
  width 6, register offset 10 (`single_unpack256_6`), P5 in `notes/design_decisions.md`;
  since the function is never called, no search result is affected.)
- Hot path summary for the default (non-ablation) search, `repeated_hierarchical_boundsum`
  (`search.rs:1234`):
  - Level 0: init plus decode **everything**.
  - Pick the superblocks above the threshold into a sorted `filter` (`search.rs:1283-1330`).
  - Level 1: init, then decode only the groups that hold filtered superblocks, using
    16 values out of each 512 decoded unless several filtered superblocks share a group.

---

## (a) What a generic codec trait must support to replace `BlockData`

A drop-in replacement for the SIMDBP variant would need:
1. **Values:** small unsigned ints, at most 8 bits (`0..=255 >> quant`). The query code
   wants them as `u16` so it can multiply by a weight without overflow
   (`live_block.rs:115,152`).
2. **Length known from outside:** `n` is the same for every term at a level, so the
   codec need not store it. Decoding takes `n` as a parameter.
3. **Encode once, offline:** `encode(&[u8 or u16]) -> bytes`, plus serde serialization
   and a size-in-bytes report.
4. **Two-phase decode with a reusable cursor:** a per-term, per-query `init`/`open` that
   builds whatever index it needs (like the prefix sum). It must work with preallocated
   state, since the hot path allocates nothing.
5. **Sequential full decode** (level 0): fill `&mut [u16]` of length `n`, or iterate
   group by group.
6. **Random-access decode of an aligned chunk** (level 1): "give me the values for
   positions `[k·s, k·s + s)`" for s = 16/32/64. Calls arrive in **increasing** order,
   so a codec may cache or decode forward. The current contract returns a whole group
   plus offset `idx % GROUP`, so the trait should expose the group size or return a slice
   already offset to `idx`.
7. **Zero padding past `n`**, so SIMD loops can read full registers. Optionally, 64-byte
   alignment (`align_block_data`).
8. **Optional `prefetch(idx)`.**
9. **Cheap all-zero regions:** most block maxes of most terms are 0, and SIMDBP spends
   0 data bits on them.
10. Nice to have: expose a group's width or max. A group of width `b` is bounded by
    `2^b − 1` without decoding, which might let the search skip groups. This is a design
    idea, not something the current code does.

The `BlockCodec` trait (u16 values <= 255, encode/decode a whole block, no cursor)
covers items 1, 3 and 5. The separate `RandomAccessCodec` trait + `GroupIndex`
(section (c), "Random access") cover item 4 (a per-row index built once into reusable
memory) and item 6 at group granularity (128 values; the caller slices out the 16/32/64
it needs, like `idx % BLOCK_SIZE` today). `Bp128` also covers item 9: an all-zero
128-value chunk costs one width byte and no data. Items 7, 8 and 10 are still open.

## (c) Codecs in this crate (`~/codecs`) and their status

| codec | file | status | bytes per value (synthetic, from `size_report`) | random access |
|---|---|---|---|---|
| `Raw` | `src/raw.rs` | done | always 1.000 | yes, 128-value groups, O(1) locate |
| `VByte` | `src/vbyte.rs` | done | 1 for 0..=127, 2 for 128..=255 | no |
| `Bp128` | `src/bp128.rs` | done | 16 × width + 1 bytes per 128 values | yes, 128-value groups, O(g) one-shot / O(1) with `GroupIndex` |
| `SimdBp128` / `SimdBp256` / `SimdBp512` | `src/simdbp/` | done (stage 5) | Parker's SIMDBP: one 8 × STRIDE-byte header per metablock + 2 × STRIDE × width bytes per group | yes, 128/256/512-value groups, O(g) one-shot / O(1) with `GroupIndex` |

All six are registered in `codecs::Codec` (`src/registry.rs`, see below).

Size report, 1M values per dataset, **each dataset encoded as ONE row**
(`cargo run --release --example size_report`). SYNTHETIC data: these numbers check the
codecs, they are not research results.

| dataset | Raw | VByte | Bp128 | SimdBp128 | SimdBp256 | SimdBp512 |
|---|---|---|---|---|---|---|
| uniform 0..=255 | 1.000 | 1.500 | 1.008 | 1.004 | 1.002 | 1.001 |
| uniform 0..=15 (4-bit) | 1.000 | 1.000 | 0.508 | 0.504 | 0.502 | 0.501 |
| all zeros | 1.000 | 1.000 | 0.008 | 0.004 | 0.002 | 0.001 |
| block-max-like (invented: 90% zero, 9% 1..=20, 1% 21..=255) | 1.000 | 1.006 | 0.865 | 0.862 | 0.946 | 0.993 |

GroupIndex RAM while a row is open (not stored): 0.0625 B/value for 128-value groups
(Raw, Bp128, SimdBp128), 0.0313 for SimdBp256, 0.0156 for SimdBp512; VByte has none.

Until stage 5 the report encoded every `block_size()` (128) values as a separate row.
That gave Raw/VByte/Bp128 exactly the same numbers as one row (they have no per-row
header; `tests/end_to_end.rs` checks this), but charged SIMDBP a whole metablock header
per 128 values (all zeros: 0.500 B/value instead of 0.001), so it was changed.

### `Bp128` format and how it compares to SIMDBP

```
[ w0 | w1 | ... | w(G-1) ][ chunk 0 data ][ chunk 1 data ] ... [ chunk G-1 data ]
  1 byte per chunk          16 × w0 bytes   16 × w1 bytes
```
- G = `ceil(n / 128)`. `n` is not stored (comes from `out.len()`), same as SIMDBP.
- Packing: `bitpacking::BitPacker4x` (4 interleaved lanes, SSE3 in release builds,
  a scalar fallback in debug builds; both write the same bytes). u16 values are widened
  to u32 for the crate and narrowed back after decoding.
- Similarities to SIMDBP: per-group max bit width, all headers before all data, width 0
  costs no data, last group zero-padded.
- Differences: groups are 128 (SIMDBP on AVX-512: 512); a width takes a whole byte
  (SIMDBP: 4 bits, packed with `pack_4`); no metablocks; the data layout is the crate's
  4-lane interleave, not SIMDBP's STRIDE-lane layout.
- Random access: chunk k's data starts at `G + 16 × (w0 + ... + w(k-1))`. Implemented
  in the "Random access" subsection below, without changing this format.

### Design decisions and limitations
- **Range check in every build.** Every `encode` checks (with a real panic, not
  `debug_assert!`) that all values are <= 255, and since stage 5 it does so **before
  writing anything** (`check_values` in `src/lib.rs`), so a rejected row leaves the
  output buffer unchanged (B1 in `notes/design_decisions.md`). Before stage 2, a release
  build silently truncated in `Raw` (256 → 0) and wrote 3-byte values in `VByte`.
- **Padding cost.** A short last chunk is padded to 128 values, which costs up to
  127 × width bits. That cost is negligible for long inputs encoded in 128-value pieces,
  but large if a caller encodes many tiny inputs. An alternative is to store the tail
  differently (raw bytes, VByte, or a scalar packer for exactly the leftover values).
- **One width byte per chunk.** Widths are 0..=8, so 4 bits would be enough (as in
  SIMDBP). That saves 0.004 B/value, which matters only for nearly all-zero data
  (all zeros: 0.008 → 0.004).
- **Outliers dominate.** On block-max-like data Bp128 gets only 0.865 B/value even though
  90% of values are 0: with 1% outliers, about 1 − 0.99^128 ≈ 72% of chunks contain at
  least one value >= 21 and are packed at up to 8 bits. Ideas to test on real data:
  smaller chunks (BitPacker1x, 32 values), PFor-style exceptions, or storing the
  outliers separately. Real block maxes may differ from this synthetic mix, so check on
  `export_data` output (stage 8) before optimizing.

### Codec registry (`src/registry.rs`, stage 3)
- `codecs::Codec` is an enum with one variant per codec (`Raw`, `VByte`, `Bp128`,
  `SimdBp128`, `SimdBp256`, `SimdBp512`).
  `Codec::ALL` lists them in report order. `name()` gives the stable display name,
  `from_name()` looks one up (case-insensitive), and `block_size()` / `encode()` /
  `decode()` forward to the codec type with a `match`. The `BlockCodec` trait and
  every byte format are unchanged; the registry only forwards calls.
- The size report loops over `Codec::ALL`, so a new codec gets a column automatically.
  The registry refactor printed byte-for-byte the same report as before (stage 3).
- Adding a codec: implement `BlockCodec`, add a variant + append it to `ALL`, add an arm
  to each `match` (the compiler points out every missing one), and update the expected
  list in `registry_lists_exactly_the_implemented_codecs`.

Open questions for later stages:
- **Dispatch cost in benchmarks.** The `match` runs once per `encode`/`decode` call
  (one 128-value block), which should be negligible, but stage 9 should time the hot
  decode loop through the generic `C: BlockCodec` path too, to confirm.
- **Parameterized codecs.** A codec with settings (e.g. Bp with 32- or 512-value chunks,
  or a PFor exception threshold) is a separate type today, so it would be a separate
  variant. If there end up being many such settings, a variant could carry them
  (`Codec::Bp { chunk: usize }`); not needed yet.
- **SIMDBP and the random-access trait.** Resolved in stage 5 without changing the
  trait: see "SIMDBP codecs" below. `GROUP_LEN = 16 × STRIDE`, `locate_groups` reads the
  4-bit headers and prefix-sums them (what `init` does), and the `Vec<u16>` storage is
  written as little-endian bytes (the same bytes as his `Vec<u16>` in x86 memory).

### Random access (`src/random_access.rs`)

**What Parker's SIMDBP does** (re-checked in `compress_simdbp.rs` / `live_block.rs`):
- A group is located with `Decompressor::accumulated_offsets`, a prefix sum of the group
  widths built by `init` (O(G) per term per query: unpack every 4-bit header with
  `unpack_4`, then sum). Nothing beyond the 4-bit headers is stored; the offset table
  is rebuilt in RAM from the headers. After `init`, `decompress_block` finds a group in
  O(1) (`offset × STRIDE`, length `STRIDE × width`).
- Each access decodes the **whole** group (512 values on AVX-512) into a cached buffer;
  the caller indexes it with `idx % BLOCK_SIZE`. The query path asks for individual
  positions (`filter_idx`) but always gets whole groups back. The register-sized
  `decompress_register` (16 values) exists only for AVX2 and is never called.
- The partial last group is zero-padded to `BLOCK_SIZE` when encoding; `n` is passed to
  `Decompressor::new(n)`, and callers stop at `vector_len` (`live_block.rs:150-154,
  1325-1336`).

**Our design.** A separate trait, `RandomAccessCodec: BlockCodec`, so `BlockCodec` and
every byte format stay unchanged and codecs that can't seek (VByte) just don't
implement it. Stateless, like `BlockCodec`: every call takes the row and `n`.
- `group_range(input, n, g)`: byte range of group g's data, from metadata only.
- `decode_group_bytes(data, out)`: decode one group from those bytes.
- `decode_group(input, n, g, out) -> usize` (provided): one-shot locate + decode,
  writes the group's values to `out[..len]` and returns `len` (`< GROUP_LEN` only for
  the partial last group). A reusable `[u16; GROUP_LEN]` buffer works for every call,
  so the hot path allocates nothing.
- `locate_groups(input, n, &mut Vec<usize>)`: all G+1 group starts in one pass.
- `GroupIndex<C>`: wraps that `Vec`. `build` once per row (O(G)), then
  `decode_group(input, g, out)` locates in O(1). Same split as SIMDBP's
  `init` / `decompress_block`. Rebuilding for another row reuses the allocation.
- Errors: invalid group index → panic "out of range"; `out` too short → "room for";
  truncated or invalid row → "width bytes" / "input ended" / "describe" /
  "invalid bit width". `GroupIndex::build` checks the whole row against `input.len()`
  once, so later O(1) lookups can't run past the buffer.

**Cost per codec.**

| codec | locate, one-shot | locate, `GroupIndex` | decode a located group |
|---|---|---|---|
| `Raw` | O(1): bytes `128g .. 128g + len` | O(1) (index not needed) | copy `len` bytes |
| `Bp128` | **O(g)**: sum of the g width bytes before it | O(G) build, then O(1) | unpack 128 values, copy `len` |
| `SimdBp*` | **O(g)**: sum of the g 4-bit header fields before it | O(G) build, then O(1) | copy the group's bytes into stack words, unpack 16 × STRIDE values, copy `len` |

Bp128 and SimdBp one-shot are not O(1): decoding every group that way costs O(G²) in
total, so use a `GroupIndex` for more than a few lookups per row.

**Metadata overhead.**
- Stored (on disk / in the encoded row): unchanged. Bp128 already stored 1 width byte
  per 128 values (0.0078 B/value), which the size report has always counted. Raw stores
  none.
- In RAM while a row is open: `GroupIndex` = 8 bytes × (G+1) ≈ 0.0625 B/value with
  128-value groups. For the running example, level 1 (1,105,228 values): G = 8,635, so
  ≈ 69 KB per open term, vs ≈ 22 KB for SIMDBP's `Decompressor` (2,159 groups of 512:
  `accumulated_offsets` 17 KB + `offsets` 5 KB). Level 0 (69,077 values): ≈ 4.3 KB.
  Storing `u32` offsets would halve this; not done yet (rows fit easily in u32, but
  `usize` keeps the code simple until benchmarks say it matters).

**Differences from SIMDBP.** 128-value groups instead of 512; 1-byte widths instead of
4-bit packed metablock headers; no metablocks; `GroupIndex` stores byte offsets (the
width is recovered as `len / 16`) instead of widths + a prefix sum in STRIDE units; no
cached current group inside the index (the caller owns the output buffer and can skip
re-decoding itself); BitPacker4x's 4-lane layout instead of SIMDBP's STRIDE lanes.

**Size report.** Unchanged byte for byte by random access (no format changed).

### SIMDBP codecs (`src/simdbp/`, stage 5)

- `SimdBp<const STRIDE>` with `SimdBp128 = SimdBp<8>`, `SimdBp256 = SimdBp<16>`,
  `SimdBp512 = SimdBp<32>`; any other STRIDE is a compile error. All three are separate
  codecs, so the bytes never depend on build flags (in Parker's code the group size is
  chosen by `cfg(target_feature)` and an index only loads in a matching build).
- **Format = Parker's `compress` output**, u16 words stored little-endian:
  `[M metablock headers, 8 × STRIDE bytes each][group data, 2 × STRIDE × w bytes each]`.
  Header m = the 4-bit widths of groups `m·GL .. (m+1)·GL` (GL = 16 × STRIDE) packed in
  the lane layout at width 4; unused slots 0. Group = values packed at the bit width of
  their max in the lane layout (value `i + j·STRIDE` → lane i, bits `j·w..`; lane i's
  word k at `k·STRIDE + i`). Last group zero-padded. `n = 0` → no bytes (Parker panics).
- **Kernels** (`src/simdbp/kernel.rs`): `Kernel::Scalar` (a port of his
  `pack_scalar`/`unpack_scalar`, writing into caller buffers) and `Sse3` / `Avx2` /
  `Avx512` (his generated kernels for widths 0..=8, vendored by
  `scripts/vendor_simdbp_kernels.py` into `src/simdbp/kernels/`, each made an
  `unsafe fn` with `#[target_feature]`). `Kernel::best(STRIDE)` picks the SIMD kernel at
  run time (`is_x86_feature_detected!`; AVX-512 needs F **and BW**), else scalar.
  `Kernel::pack`/`unpack` are safe: they check stride, width, slice lengths, that every
  value fits the width (his SIMD pack doesn't mask), and CPU support before any SIMD call.
- **Reading headers** uses a direct formula (group g → lane `g % STRIDE`, field
  `j = (g % GL) / STRIDE` → word `(j/4)·STRIDE + lane`, bit `4·(j%4)`), not a kernel, so
  decoding headers is independent of the code that packed them.
- **No allocation on decode / random access**: stack buffers (`[u16; 512]` values,
  `[u16; 256]` words). Group bytes are copied into the word buffer (`from_le_bytes`), so
  any alignment and byte order work; a zero-copy view is a possible stage-9 optimization.
  The vendored kernels use only unaligned loads/stores (`loadu`/`lddqu`/`storeu`,
  checked), so the 2-byte-aligned stack buffers are valid inputs.
- **Verified against Parker's code**: `tools/simdbp_oracle` (separate nightly crate,
  path dependency on his repo, read-only) built 3 times (sse / avx2 / avx512) writes
  `tests/data/simdbp/simdbp{128,256,512}.txt`: 25 cases each with his `compress` output
  (full bytes when <= 32 KiB, otherwise length + FNV-1a hash), his `Decompressor` widths
  and offsets, and hashes of his scalar `transcode` to the other sizes. `tests/simdbp.rs`
  requires our bytes to be identical (scalar and SIMD kernels), our widths/offsets to
  equal his, and our other-size encodings to equal his transcodes; it also checks that
  the cases put a nonzero width in every header slot (every word, 4-bit position, and
  lane), make each of the 4 bits of every slot's field both 1 and 0 in some case (width
  8 and width 7 in every slot), put width 8 in every slot of two whole metablocks, and
  have nonzero widths in at least three metablocks. See `notes/design_decisions.md` for what this
  does and doesn't prove, and for the issues the oracle reproduced in his code (stale
  `Decompressor` cache, AVX2 width-6 bug).
- **Which kernel ran** is recorded by a test-only counter (`kernel::trace`, compiled only
  under `cfg(test)`, so normal and benchmark builds don't contain it); the unit tests in
  `src/simdbp/kernel_selection_tests.rs` use it to prove a forced kernel and the default
  `Kernel::best` path really execute the SSE3 / AVX2 / AVX-512 code, and print `SKIPPED`
  on CPUs without those instructions.

### Test map: what each test file proves

| file | checks | independent of our own decoder? |
|---|---|---|
| `tests/simdbp.rs` | SIMDBP vs Parker's golden vectors; hand-computed bytes (incl. header word 1, lanes ≥ 16, second metablock); header-slot coverage; scalar = SIMD kernels; format details; errors | **yes** (Parker's output, hand calculation) for the golden and by-hand tests; the rest are self-consistency |
| `tests/bp128_layout.rs` | Bp128 bytes vs a model of the BitPacker4x layout written in the test, widths 0..=8, partial chunks, every value 0..=255 | **yes** (independent model; run in debug and release) |
| `tests/roundtrip.rs` | round trips, VByte/Raw/Bp128 known bytes, range check, registry = direct calls | round trips: no; known bytes: yes |
| `tests/random_access.rs` | every group one-shot and via `GroupIndex` vs sequential decode; exact Bp128 offsets; errors | mostly no (self-consistency); Bp128 offsets by hand: yes |
| `tests/contracts.rs` | B1 (buffer unchanged after a rejected value), stale-index regression (P1-style), truncated input, B2 lenient decoding, B3 wrong `n` | pins agreed behavior |
| `tests/boundaries.rs` | GL² − 1, GL², GL² + 1 rows for every codec, sizes vs an independent formula, scalar = SIMD; opt-in ~8.8M-value stress test (`--ignored`) | sizes: yes; values: self-consistency |
| `tests/end_to_end.rs` | one 270,001-value row through the registry, sizes computed independently | sizes: yes |
| `src/simdbp/kernel_selection_tests.rs` | which kernel actually ran | — |

Keep these distinctions in mind when reading results:
- Byte compatibility with Parker's code does not mean equal speed (see the performance
  caveat in `notes/design_decisions.md`).
- Passing tests on synthetic data says nothing about compression on real block maxes.
- A test that compares our encoder with our decoder doesn't verify the format.
- A hash match shows agreement for the tested input, not compatibility in general.

### Status (same as `CLAUDE.md`)
Done (all on `main`): Raw, VByte, Bp128, codec registry, random access, the SIMDBP port
and its correctness audit, the real-data grid loader with `grid_bench` size/speed
modes, and the stats mode with analytic size estimates (incl. the hybrid estimate).

Next: prototype the **hybrid group format** (sparse groups stored as position + value
pairs, dense groups bit-packed). Measure decode speed first, then size.

## (b) Questions to verify yourself (not answered here)

1. **Register layout.** Using `pack_scalar`/`unpack_scalar` (`compress_simdbp.rs:17-59`)
   with STRIDE = 32: which 16 element indices does lane 0 hold? After unpacking, does
   output register `j` hold consecutive indices? Which of the two comments at `:8` and
   `:11` is correct?
2. **The quant = 8 case.** What does `(200u8) >> 8` evaluate to in a `--release` build
   vs. a debug build? Try it in a scratch program. How does that explain the
   `if self.quant == 8` branch at `inverted_index.rs:151` and `if quant >= 8` at
   `search.rs:187` and `:352`?
3. **Cost of `init`.** For the running example (level 1, AVX-512), how many u16s does
   `Decompressor::init` read, and how many prefix-sum entries does it write, per query
   term? Is it called for terms whose groups are never touched by the filter
   (`live_block.rs:1231-1233`)? Compare that with the data actually decoded for a query
   with a small filter.
4. **The unused register path.** In `unified_simdbp`, compare the condition on
   `live_block.rs:1102` with what gets pushed on `:1103`. Is the pushed (score, id) the
   one that was compared? Does it matter, given who calls this function?
5. **The ASC leftovers.** At `live_block.rs:726`, the loop runs up to
   `query_range_maxs[0].len()`. Is that the number of block maxes or the length of the
   compressed `Vec<u16>`? What would happen with each?

## (d) Real-data loader (stage 8, branch `feature/grid-loader`)

| file | what it does | independent of our own decoder? |
|---|---|---|
| `src/grid.rs` | `Grid`: read-only `memmap2` view of an `export_data` grid (`u32 n_terms`, `u32 n_blocks`, u8 T×C rows); the header is checked against the file length (`8 + T × C`) before any row is read; errors are `Result`s, not panics. `release_row` drops a finished row's pages (plus 2 MiB behind it, because Linux fault-around maps a 64 KiB window) so streaming a 31 GB grid keeps RSS at a few MB. `QueryTerms` parses `._queries.bin` (must be consumed exactly). `assign_strata` (S0 = empty, S1-S4 = quartiles of nonzero superblocks). `size_scan`: every row × every codec, round trip checked. | header/length checks and the query parser: yes. `size_scan` round trips: no (our encoder vs our decoder; SIMDBP bytes are pinned to Parker's by `tests/simdbp.rs`). |
| `examples/grid_bench.rs` | CLI. `--mode size`: whole-grid exact totals overall/per stratum + Raw + "nonzero × 1 B" reference. `--mode speed`: stratified sample + top terms + query terms (weighted by #queries), 1 warm-up + median of N, reports which SIMDBP kernel ran. Refuses to overwrite outputs. | n/a |
| `tests/grid.rs` | synthetic grids in `target/tmp` (exact rows after `release_row`, wrong length rejected, `size_scan` bytes = direct `encode` lengths, stratum totals add up); smoke grid end-to-end (shapes 15,572 × 455 / 29; **every superblock max = max of its 16 block maxes**, a codec-independent check of the two export files; every row round-trips; 6,980 queries, all term ids valid). Missing smoke files → SKIPPED unless `GRID_SMOKE_REQUIRE=1`. | the superblock/block consistency check and the shape checks: yes. |

On nairobi (AVX2, no AVX-512): `Kernel::best` gives SimdBp128 → SSE3, SimdBp256 → AVX2, **SimdBp512 → Scalar**, so SimdBp512 timings there are scalar-code timings, not AVX-512.

## (e) Distribution stats and size ESTIMATES (branch `feature/grid-stats`)

| file | what it does | independent of our own decoder? |
|---|---|---|
| `src/stats.rs` | `Stats::add_row` scans one row once: value histogram (0..=255), maximal zero runs (incl. leading/trailing) and gaps between consecutive nonzeros in power-of-2 buckets, nonzeros per group for G = 128/256/512 (256/512 built by merging 128-chunks). Size numbers: (i) SimdBp128 from the 128-group widths (64 B header per 128 groups + 16 B per bit of width), split into header fields of all-zero groups / non-empty groups / unused slots / data (also data by nonzeros per group); (ii) ESTIMATE position + value = per row γ(nnz+1) + Σ γ(gap, first = pos+1) + 8 bits per value, rounded up per row; (iii) ESTIMATE ⌈groups/8⌉ bitmap bytes + SimdBp128 of the non-empty groups only. (iv) ESTIMATE hybrid: SimdBp128's headers + 1 flag bit per 128-group; each non-empty group dense (16·w B) or sparse (⌈15k/8⌉ B of 7-bit position + 8-bit value pairs, k ≤ 15 so the count fits the 4-bit header field), whichever is strictly smaller (`hybrid_group_bytes`). `check_row_estimates` compares (i) and the SimdBp128 part of (iii) with the real encoder; `stats_scan` runs it on every row and panics on a mismatch. `merge` sums strata. | (i)/(iii) are checked against the encoder's output LENGTH (whose bytes are pinned to Parker's by `tests/simdbp.rs`); (ii) is pure arithmetic, checked against a brute-force model in the tests. |
| `examples/grid_bench.rs` | `--mode stats`: writes `<out>_stats.md` and `<out>_stats_{values,runs,groups,estimates,per_term}.csv` (long-format CSVs, one line per number), overall + per stratum. | n/a |
| `tests/stats.rs` | hand-computed rows (every bucket and byte count derived in comments), two-metablock and empty rows, random rows vs encoder and vs an independent positions-based model, merge = single scan, `stats_scan` on a synthetic grid file, smoke grid end-to-end (value-hist sum, zero-run total = zeros, gaps = nonzeros − non-empty rows, SimdBp128 total = direct encode). | the brute-force model and the hand-computed cases: yes. |

## (f) Codec lab (branch `explore/codec-bench`)

A fast offline loop for codec ideas, measured the way search reads block maxes: one
16-value **window** (the 16 blocks under one superblock) at a time.

| file | what it does | independent of our own decoder? |
|---|---|---|
| `src/lab/mod.rs` | `LabCodec` trait (encode → ready-to-read row; `stored_bytes`/`parts` = meta/dense/sparse bytes; `decode_window`; `decode_all`), `LabEntry` (every lab codec as a value, `accept(visitor)` → generic call, `f2()`/`all()`/`from_name`), power-of-two list-length bins (`bin_of`: bin b = [2^(b−1), 2^b), bin 0 = empty), SplitMix64 + weighted sampling. Separate from `BlockCodec`/registry on purpose: experiments don't touch the byte-exact SIMDBP port. | n/a |
| `src/lab/basic.rs` | `Raw`; `SimdBp128/256` = the crate's byte-exact encoder, read zero-copy as u16 words with in-memory group starts (like `Decompressor::init`, not counted as stored bytes); a window unpacks its whole group, width-0 groups short-cut to zeros. | SIMDBP bytes: yes (pinned to Parker's by `tests/simdbp.rs`). |
| `src/lab/hybrid.rs` | **`ParkerHybridRepro` = OUR reconstruction of Parker's verbal description, not his code**: 256-value groups, u32 offset + u8 header per group, dense = AVX2 SIMDBP group, sparse = sorted (u8 pos, u8 value) pairs, whichever is strictly smaller. Variants: `MASK` (16-bit non-empty-window mask per sparse group), `BRANCHLESS` (two fixed-step binary searches, `lower_bound_pos`), `sparse_max` (threshold sweep, `_T{T}`). | no |
| `src/lab/pfor.rs` | `PFor256`: per group b = argmin 32b + 2·exceptions(b); low bits SIMDBP-packed, exceptions as (pos, full value) words, patched after unpack. | no |
| `src/lab/ef.rs` | `EliasFanoPosVal`: nonzero positions as one `sucds` 0.11 Elias-Fano sequence (rank enabled) + u8 values; window = two ranks + iterate. | EF code is sucds' |
| `examples/codec_lab.rs` | Bench. Scan (every term, both levels, every codec, round trip + random windows checked) → sizes per (level, codec, bin) and the superblock-bound numbers (idea e). Speed (blocks): per bin, ≤ `--pool` terms weighted by dev-query use, random (term, window) samples in random order → `ns_window`, nonzero windows only → `ns_window_nz`, whole-row decode → `ns_value_full` (also superblock rows). Outputs `<out>.csv`, `_bins.csv`, `_sbbound.csv`, `.md`; refuses to overwrite. | n/a |
| `scripts/plot_codec_lab.py` | gnuplot PNGs: bits/nonzero and ns/window by bin (≤ 8 codecs, validated palette + point shapes), threshold-sweep curve. | n/a |
| `tests/lab.rs` | every lab codec on synthetic rows (13 lengths incl. 0, 1, 15–17, 255–257, partial groups; 7 densities; clustered) and every row of both smoke grids: whole row AND every window; parts add up; hand-computed hybrid sizes and tie rules; threshold behaviour; T0 payload = SimdBp256 payload; PFor payload ≤ hybrid payload. | hand-computed cases: yes; round trips: no. |

Caveats: random windows, no group caching between calls (Parker's `Decompressor` keeps the last group, and search visits superblocks in sorted order), so `ns_window` is an uncached upper bound for SIMDBP-style codecs. All timings: nairobi P-core (`taskset -c 2`), AVX2 kernels.

## (g) Iteration K: trace replay (branch `k-replay`)
- `LabCodec::decode_group` (256-value group, default = 16 windows) and `prefetch_group` (default no-op,
  `HAS_PREFETCH`): overridden for Raw, SimdBp128/256, SimdBp256+Window, Hybrid*, HybridCompact*, Chunked
  posting codecs and PEF.
- `src/lab/replay.rs`: trace parser (hp-lab `search --trace-reads` format), replay policies window / group /
  adaptive (+ prefetch), checksum against the plain values, `AccessStats` (K1).
- `examples/trace_replay.rs`: the bench; `tests/lab_replay.rs`: decode_group == decode_all for every codec,
  every policy == reference checksum for every codec.
- Measured (2026-11-15; details in `~/lsp-work/checkpoints/K1.md`, `K2.md`, `K5.md`):
  - Real reads cluster: 55.5% (config A) / 89.8% (B) of reads hit the term's current 256-group, against 0.02% in
    the random lab.
  - With group reuse, ParkerHybridRepro_T32 ≈ SimdBp256 (12.5 vs 13.0 ns/read at A, 3.09 vs 3.01 at B) at 0.38×
    the bytes. Idx8 is ~40% slower than SimdBp256 in group mode. The mask/meta layout flips to a loss.
  - The H4 smoothed mix still wins: −25% (A) / −12% (B) vs ParkerHybridRepro at 2.5 GB.
  - **Calibration warning:** the replay under-predicts hp-lab end-to-end costs. Idx8 group mode was predicted at
    ~+1 ms/query at B; hp-lab `--hybrid-reuse` measured +8.5 ms. The replay ranked window extract behind group
    decode at B, but end-to-end it wins (−3%). Use the replay for codec ordering, not for absolute search cost.
- End-to-end check in hp-lab (iteration L, 2026-11-15; `~/lsp-work/checkpoints/L1.md`, `L6.md`): the K2 ordering
  **held**. ParkerHybridRepro T32 read with SIMDBP's decode-cache loop is +0.8% (A) / +1.2% (B) vs SIMDBP in
  `search` at 4.06 vs 12.21 GB of block maxes. T64 is +0.9% / +2.9%. The Idx8 cursor (R) stays +4.6% / +82%. The
  replay's per-read gap (T32 ≈ SimdBp256 ±3%) matched the measured end-to-end gap here, because the T loop has the
  same shape as SIMDBP's. The Idx8 cursor's ~8× under-prediction came from loop overhead that the replay does not
  model.

## (h) Overnight research loop (2026-11-22): end-to-end decisions moved to hp-lab
- Lab benches (random windows, K replay) are no longer used to accept or reject a format: random windows ranked
  formats wrongly, and the replay under-predicted real cost up to ~8×. Every candidate is now decided by
  hp-lab's load-once **paired benchmark** (`hp-lab` branch `loop-harness`: `bin/paired_bench.rs`, `src/lab/`):
  Parker's SIMDBP path vs the candidate in one process, ABBA batches of 200 queries, exact ranking comparison.
  Procedure and rules: `~/lsp-work/loop/HARNESS.md`, `LOOP.md`; results `~/lsp-work/results/loop/`.
- Codecs from this crate used end to end: `PartitionedEf` (hp-lab `--cold-pef-frac`), `lab::packed_pairs`
  (`--thr-packed`). Both remain path dependencies of hp-lab; a variant that needs a new codec adds it here with
  its own tests, then wires it in hp-lab behind a flag.
- Harness noise floor (A/A, 51 batch pairs): config A IQR 0.61 pp, config B 0.20 pp; T32 reproduced at
  4,064,344,270 B, A −0.44 % / B +0.72 % (research_log entry 0).
