//! The bytes of `sb_containers_res`, unchanged on purpose. Only the timed reader differs
//! (`src/access/readers/sb_containers_res_simd.rs`): it reads widths and residuals with AVX2
//! and BMI2, to tell the cost of the layout from the cost of a scalar reader.

use super::sb_containers_res::SbContainersRes;
use crate::bs1::{Bs1Format, Encoded, Posting};

pub struct SbContainersResSimd;

impl Bs1Format for SbContainersResSimd {
    fn name(&self) -> &'static str {
        "sb_containers_res_simd"
    }

    fn describe(&self) -> &'static str {
        "Exactly the bytes of sb_containers_res (containers, and values as superblock maximum - \
         value at a stored 4-bit width), read with AVX2 and BMI2 instead of scalar code."
    }

    fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        SbContainersRes.encode(docs, sb, postings)
    }

    fn decode_blocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        SbContainersRes.decode_blocks(docs, sb, enc)
    }

    fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        SbContainersRes.decode_superblocks(docs, sb, enc)
    }
}

#[cfg(test)]
mod tests {
    use super::super::sb_containers_res::tests::edge_lists;
    use super::*;
    use crate::bs1::superblock_maxima;

    #[test]
    fn same_bytes_as_sb_containers_res() {
        for sb in [32, 64, 128] {
            let (docs, mut lists) = edge_lists(sb);
            lists.push(vec![]);
            for list in &lists {
                let (a, b) = (
                    SbContainersResSimd.encode(docs, sb, list),
                    SbContainersRes.encode(docs, sb, list),
                );
                assert_eq!((&a.blocks, &a.superblocks), (&b.blocks, &b.superblocks));
                assert_eq!(SbContainersResSimd.decode_blocks(docs, sb, &a), *list);
                assert_eq!(
                    SbContainersResSimd.decode_superblocks(docs, sb, &a),
                    superblock_maxima(list, sb)
                );
            }
        }
    }
}
