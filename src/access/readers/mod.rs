//! Registry of the readers (NOT frozen: the coder adds one line per new format).
//!
//! To add the readers of format `foo`:
//! 1. write `src/access/readers/foo.rs` with a `pub struct Reader;` that implements
//!    `crate::access::Layout` (counting: every byte comes through the `Probe`) and
//!    `crate::access::timed::Timed` (the same steps without logging, which is what is timed);
//! 2. add the line `foo,` at the end of the list below. Nothing else changes.
//!
//! The file name, the format's name and `Timed::NAME` must be the same. The frozen tests
//! (`reader_check_*` in `tests/access.rs` and `tests/access_timed.rs`) then compare both
//! readers with the postings and with each other. `t56_fdir.rs` is the simplest example.

register! {
    simdbp,
    pef,
    sb_containers,
    t56_fdir,
    bic_pfor32_sbd_res_dir,
    bic_pfor32_sbp_res_dir,
    mix1_t56_sbc,
    t56sb_containers,
    t56_bitmap,
    sb_containers_simd,
    sb_containers_packed,
    mix5_t56_sbc,
    sb_containers_res,
    sb_containers_nibbles,
    bp128_skip,
    sb_containers_nibbles_implied,
    pfor128_skip,
    sb_containers_res_simd,
    alt_packed_sparse_skip,
    t56_bitmap_sizes,
    alt_dense_sparse_search,
    s16_pfor128_skip,
    qmx_pfor128_skip,
    mask_tree_nibbles,
    min_nibbles_pfor,
}
