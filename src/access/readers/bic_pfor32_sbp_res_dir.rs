//! Readers of `bic_pfor32_sbp_res_dir`: those of `bic_pfor32_sbd_res_dir`, plus the coded
//! superblock numbers that make the all-maxima read possible without the documents.

pub type Reader = super::bic_pfor32_sbd_res_dir::Bic<true>;
