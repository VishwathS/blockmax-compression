// Dry run 20261216-09 checks that the second queued task starts from the base branch.
//! Parker's dense SIMDBP rows, built from occupied groups only.
use crate::bs1::{Bs1Format, Encoded, Posting};
use crate::{SimdBp256, simdbp::Kernel};

pub struct Simdbp;

const STRIDE: usize = 16;
const GROUP: usize = 256;

impl Bs1Format for Simdbp {
    fn name(&self) -> &'static str {
        "simdbp"
    }

    fn describe(&self) -> &'static str {
        "Dense document impacts and superblock maxima are packed in groups of 256 at each group's maximum bit width."
    }

    fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        Encoded {
            blocks: encode_row(docs, 1, postings),
            superblocks: encode_row(docs, sb, postings),
        }
    }

    fn decode_blocks(&self, docs: u32, _: u32, enc: &Encoded) -> Vec<Posting> {
        decode_row(docs as usize, &enc.blocks)
    }

    fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        decode_row(docs.div_ceil(sb) as usize, &enc.superblocks)
    }
}

fn pack(kernel: Kernel, width: usize, values: &[u16], dst: &mut [u8]) {
    let mut words = [0u16; 8 * STRIDE];
    let words = &mut words[..width * STRIDE];
    kernel.pack(STRIDE, width, values, words);
    for (bytes, word) in dst.as_chunks_mut::<2>().0.iter_mut().zip(words) {
        bytes.copy_from_slice(&word.to_le_bytes());
    }
}

fn encode_row(docs: u32, span: u32, postings: &[Posting]) -> Vec<u8> {
    let n = docs.div_ceil(span) as usize;
    let kernel = Kernel::best(STRIDE);
    let headers = SimdBp256::headers_len(n);
    let mut out = vec![0; headers];
    // One 4-bit width per group, padded to complete the final header.
    let mut widths = vec![0u16; SimdBp256::num_metablocks(n) * GROUP];
    let group_docs = span * GROUP as u32;
    for chunk in postings.chunk_by(|a, b| a.0 / group_docs == b.0 / group_docs) {
        let mut values = [0u16; GROUP];
        let mut max = 0;
        for &(doc, impact) in chunk {
            let slot = &mut values[(doc / span) as usize % GROUP];
            *slot = (*slot).max(u16::from(impact));
            max = max.max(impact);
        }
        let width = (u8::BITS - max.leading_zeros()) as usize;
        widths[(chunk[0].0 / group_docs) as usize] = width as u16;
        let start = out.len();
        out.resize(start + SimdBp256::group_data_bytes(width), 0);
        pack(kernel, width, &values, &mut out[start..]);
    }
    for (header, fields) in out[..headers]
        .as_chunks_mut::<{ SimdBp256::HEADER_BYTES }>()
        .0
        .iter_mut()
        .zip(widths.as_chunks::<GROUP>().0)
    {
        pack(kernel, 4, fields, header);
    }
    out
}

fn decode_row(n: usize, bytes: &[u8]) -> Vec<Posting> {
    let kernel = Kernel::best(STRIDE);
    let mut pos = SimdBp256::headers_len(n);
    let mut values = [0u16; GROUP];
    let mut postings = Vec::new();
    for group in 0..n.div_ceil(GROUP) {
        let width = SimdBp256::group_width(bytes, n, group);
        if width == 0 {
            continue;
        }
        let end = pos + SimdBp256::group_data_bytes(width);
        let base = group * GROUP;
        let row = &mut values[..GROUP.min(n - base)];
        SimdBp256::decode_group_bytes_with(kernel, &bytes[pos..end], row);
        for (i, &value) in row.iter().enumerate() {
            if value != 0 {
                postings.push(((base + i) as u32, value as u8));
            }
        }
        pos = end;
    }
    assert_eq!(pos, bytes.len());
    postings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        BlockCodec,
        bs1::{Check, check_roundtrip},
    };

    fn compare(docs: u32, postings: &[Posting]) {
        let mut dense = vec![0u16; docs as usize];
        for &(doc, impact) in postings {
            dense[doc as usize] = impact.into();
        }
        let mut blocks = Vec::new();
        SimdBp256::encode(&dense, &mut blocks);
        for sb in [32, 64, 128] {
            let maxima: Vec<_> = dense
                .chunks(sb as usize)
                .map(|chunk| *chunk.iter().max().unwrap())
                .collect();
            let mut superblocks = Vec::new();
            SimdBp256::encode(&maxima, &mut superblocks);
            let enc = Simdbp.encode(docs, sb, postings);
            assert_eq!(enc.blocks, blocks);
            assert_eq!(enc.superblocks, superblocks);
            assert_eq!(
                check_roundtrip(&Simdbp, docs, sb, postings, &enc),
                Check::Ok
            );
        }
    }

    #[test]
    fn sparse_matches_dense_simdbp256() {
        compare(0, &[]);
        compare(100_003, &[]);
        compare(257, &[(256, 255)]);
        compare(
            8_841_823,
            &[
                (0, 255),
                (1, 3),
                (255, 1),
                (256, 2),
                (65535, 7),
                (65536, 8),
                (8_841_822, 129),
            ],
        );
        let mut seed = 42u32;
        let mut random = Vec::new();
        for doc in 0..100_003 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            if seed >> 24 == 0 {
                random.push((doc, (seed % 255 + 1) as u8));
            }
        }
        compare(100_003, &random);
    }
}
