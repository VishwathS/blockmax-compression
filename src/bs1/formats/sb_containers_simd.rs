//! The bytes of `sb_containers`, unchanged on purpose. Only the timed reader differs
//! (`src/access/readers/sb_containers_simd.rs`): it places 16 values per step with byte
//! shuffles, to tell the cost of the layout from the cost of a scalar reader.

use super::sb_containers::SbContainers;
use crate::bs1::{Bs1Format, Encoded, Posting};

pub struct SbContainersSimd;

impl Bs1Format for SbContainersSimd {
    fn name(&self) -> &'static str {
        "sb_containers_simd"
    }

    fn describe(&self) -> &'static str {
        "Exactly the bytes of sb_containers (position array or bitmap per superblock, raw one-byte \
         values, chunks of 256 superblocks), read with AVX2 byte shuffles instead of scalar code."
    }

    fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        SbContainers.encode(docs, sb, postings)
    }

    fn decode_blocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        SbContainers.decode_blocks(docs, sb, enc)
    }

    fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        SbContainers.decode_superblocks(docs, sb, enc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_bytes_as_sb_containers() {
        // Every third document, then a run of full superblocks.
        let mut p: Vec<Posting> = (0..30_000).map(|i| (3 * i, 1 + (i % 255) as u8)).collect();
        p.extend((90_000..95_000).map(|d| (d, 1 + (d % 255) as u8)));
        for sb in [32, 64, 128] {
            for list in [&p[..], &p[..1], &[]] {
                let (a, b) = (
                    SbContainersSimd.encode(95_000, sb, list),
                    SbContainers.encode(95_000, sb, list),
                );
                assert_eq!((&a.blocks, &a.superblocks), (&b.blocks, &b.superblocks));
                assert_eq!(SbContainersSimd.decode_blocks(95_000, sb, &a), list);
            }
        }
    }
}
