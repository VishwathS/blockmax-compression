//! Registry of block-size-one formats (NOT frozen: the coder adds one line per new format).
//!
//! To add a format `foo`:
//! 1. write `src/bs1/formats/foo.rs` with a unit struct implementing `crate::bs1::Bs1Format`;
//! 2. add `pub mod foo;` below and `&foo::Foo` to [`ALL`].
//!
//! The generic tests in `tests/bs1_formats.rs` then check it on synthetic edge cases, and the
//! frozen benchmark `examples/bs1_bench.rs --format foo` measures it on the real data.

use super::Bs1Format;

pub mod alt_dense_packed_sparse;
pub mod alt_dense_sparse;
pub mod alt_dense_sparse_search;
pub mod alt_packed_sparse_skip;
pub mod bic_huff_sbd;
pub mod bic_pfor32_sbd;
pub mod bic_pfor32_sbd_dir;
pub mod bic_pfor32_sbd_res;
pub mod bic_pfor32_sbd_res_dir;
pub mod bic_pfor32_sbp_res_dir;
pub mod bic_vpack32_sbd;
pub mod bp128_skip;
pub mod clip128_bic_pfor32_sbd;
pub mod clip64_bic_pfor32_sbd;
pub mod mask_tree_nibbles;
pub mod min_nibbles_pfor;
pub mod mix1_t56_sbc;
pub mod mix5_t56_sbc;
pub mod optpfd_pfor32_sbd;
pub mod pairs;
pub mod pef;
pub mod pef_vpack32;
pub mod pef_vpack32_sbd;
pub mod pef_vpack32_sbd_res;
pub mod per_term_min;
pub mod pfor128_skip;
pub mod qmx_pfor128_skip;
pub mod s16_pfor128_skip;
pub mod sb_containers;
pub mod sb_containers_nibbles;
pub mod sb_containers_nibbles_implied;
pub mod sb_containers_packed;
pub mod sb_containers_res;
pub mod sb_containers_res_simd;
pub mod sb_containers_simd;
pub mod sb_high_nibble;
pub mod simdbp;
pub mod t56_bitmap;
pub mod t56_bitmap_sizes;
pub mod t56_fdir;
pub mod t56sb_containers;

/// Every registered format. Names must be unique.
pub const ALL: &[&dyn Bs1Format] = &[
    &alt_dense_packed_sparse::AltDensePackedSparse,
    &alt_dense_sparse::AltDenseSparse,
    &alt_packed_sparse_skip::AltPackedSparseSkip,
    &alt_dense_sparse_search::AltDenseSparseSearch,
    &bic_huff_sbd::BicHuffSbd,
    &bic_pfor32_sbd::BicPfor32Sbd,
    &bic_pfor32_sbd_dir::BicPfor32SbdDir,
    &bic_pfor32_sbd_res::BicPfor32SbdRes,
    &bic_pfor32_sbd_res_dir::BicPfor32SbdResDir,
    &bic_pfor32_sbp_res_dir::BicPfor32SbpResDir,
    &bic_vpack32_sbd::BicVpack32Sbd,
    &bp128_skip::Bp128Skip,
    &clip128_bic_pfor32_sbd::Clip128BicPfor32Sbd,
    &clip64_bic_pfor32_sbd::Clip64BicPfor32Sbd,
    &mask_tree_nibbles::MaskTreeNibbles,
    &min_nibbles_pfor::MinNibblesPfor,
    &mix1_t56_sbc::Mix1T56Sbc,
    &mix5_t56_sbc::Mix5T56Sbc,
    &optpfd_pfor32_sbd::OptpfdPfor32Sbd,
    &pairs::Pairs,
    &pef::PefBoth,
    &pef_vpack32::PefVpack32,
    &pef_vpack32_sbd::PefVpack32Sbd,
    &pef_vpack32_sbd_res::PefVpack32SbdRes,
    &per_term_min::PerTermMin,
    &pfor128_skip::Pfor128Skip,
    &s16_pfor128_skip::S16Pfor128Skip,
    &qmx_pfor128_skip::QmxPfor128Skip,
    &sb_containers::SbContainers,
    &sb_containers_simd::SbContainersSimd,
    &sb_containers_packed::SbContainersPacked,
    &sb_containers_res::SbContainersRes,
    &sb_containers_res_simd::SbContainersResSimd,
    &sb_containers_nibbles::SbContainersNibbles,
    &sb_containers_nibbles_implied::SbContainersNibblesImplied,
    &sb_high_nibble::SbHighNibble,
    &simdbp::Simdbp,
    &t56_bitmap::T56Bitmap,
    &t56_bitmap_sizes::T56BitmapSizes,
    &t56_fdir::T56Fdir,
    &t56sb_containers::T56sbContainers,
];

/// Looks a format up by name.
pub fn by_name(name: &str) -> Option<&'static dyn Bs1Format> {
    ALL.iter().copied().find(|f| f.name() == name)
}
