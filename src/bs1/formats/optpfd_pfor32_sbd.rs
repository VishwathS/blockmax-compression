//! `bic_pfor32_sbd` with OptPFD document gaps instead of binary interpolative positions.
//!
//! `blocks`: `u32` posting count, then per 128 postings: varint (last document - `lo`),
//! varint payload length, payload; then the block values of `bic_pfor32_sbd`.
//! `lo` is 0 for the first block and the previous block's last document + 1 after that.
//! The payload is one OptPFD stream of `doc - previous - 1` (the first: `doc - lo`) for
//! every document of the block except the last. It is empty for a one-posting block.

use super::bic_pfor32_sbd::{read_values, write_values};
use super::bic_vpack32_sbd::{read_varint, write_varint};
use super::pef_vpack32;
use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};
use crate::lab::optpfd::{pfd_decode, pfd_encode};

pub struct OptpfdPfor32Sbd;
const BLOCK: usize = 128;

fn write_positions(postings: &[Posting]) -> Vec<u8> {
    let mut out = (postings.len() as u32).to_le_bytes().to_vec();
    let mut gaps = Vec::with_capacity(BLOCK);
    let mut payload = Vec::new();
    let mut lo = 0;
    for chunk in postings.chunks(BLOCK) {
        let (&(last, _), prefix) = chunk.split_last().unwrap();
        gaps.clear();
        // The smallest document the next one could be.
        let mut next = lo;
        for &(doc, _) in prefix {
            gaps.push(doc - next);
            next = doc + 1;
        }
        payload.clear();
        if !gaps.is_empty() {
            pfd_encode(&gaps, &mut payload);
        }
        write_varint(last - lo, &mut out);
        write_varint(payload.len() as u32, &mut out);
        out.extend_from_slice(&payload);
        lo = last + 1;
    }
    out
}

/// Returns the documents and the bytes that follow the position blocks (the values).
fn positions(mut bytes: &[u8]) -> (Vec<u32>, &[u8]) {
    let n = u32::from_le_bytes(bytes[..4].try_into().unwrap());
    bytes = &bytes[4..];
    let mut docs = vec![0; n as usize];
    let mut padded = Vec::new();
    let mut lo = 0;
    for chunk in docs.chunks_mut(BLOCK) {
        let (last, prefix) = chunk.split_last_mut().unwrap();
        *last = lo + read_varint(&mut bytes);
        let len = read_varint(&mut bytes) as usize;
        let (payload, rest) = bytes.split_at(len);
        bytes = rest;
        if !prefix.is_empty() {
            // `pfd_decode` may read one word past its input, so give it zeros to read.
            padded.clear();
            padded.extend_from_slice(payload);
            padded.resize(len + 4, 0);
            pfd_decode(&padded, prefix.len(), prefix);
            // Turn the gaps back into documents with a running sum.
            let mut next = lo;
            for doc in prefix {
                *doc += next;
                next = *doc + 1;
            }
        }
        lo = *last + 1;
    }
    (docs, bytes)
}

impl Bs1Format for OptpfdPfor32Sbd {
    fn name(&self) -> &'static str {
        "optpfd_pfor32_sbd"
    }

    fn describe(&self) -> &'static str {
        "OptPFD document gaps in blocks of 128 determine occupied superblocks. Chunks of 32 use patched block values and max-width superblock maxima."
    }

    fn encode(&self, _docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        let mut blocks = write_positions(postings);
        write_values(postings, &mut blocks);
        let mut superblocks = Vec::new();
        pef_vpack32::write_values(&superblock_maxima(postings, sb), &mut superblocks);
        Encoded {
            blocks,
            superblocks,
        }
    }

    fn decode_blocks(&self, _docs: u32, _sb: u32, enc: &Encoded) -> Vec<Posting> {
        let (docs, values) = positions(&enc.blocks);
        read_values(&docs, values)
    }

    fn decode_superblocks(&self, _docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        let (mut docs, _) = positions(&enc.blocks);
        for doc in &mut docs {
            *doc /= sb;
        }
        docs.dedup();
        pef_vpack32::read_values(&docs, &enc.superblocks)
    }
}

#[cfg(test)]
mod tests {
    use super::super::bic_pfor32_sbd::BicPfor32Sbd;
    use super::super::bic_vpack32_sbd::positions as bic_positions;
    use super::*;

    const DOCS: u32 = 8_841_823;

    fn list(docs: impl IntoIterator<Item = u32>) -> Vec<Posting> {
        docs.into_iter().map(|d| (d, (d % 255 + 1) as u8)).collect()
    }

    fn check(list: &[Posting]) {
        let reference = OptpfdPfor32Sbd.encode(DOCS, 32, list);
        for sb in [32, 64, 128] {
            let enc = OptpfdPfor32Sbd.encode(DOCS, sb, list);
            let base = BicPfor32Sbd.encode(DOCS, sb, list);
            assert_eq!(enc.blocks, reference.blocks);
            assert_eq!(enc.superblocks, base.superblocks);
            assert_eq!(positions(&enc.blocks).1, bic_positions(&base.blocks).1);
            assert_eq!(OptpfdPfor32Sbd.decode_blocks(DOCS, sb, &enc), list);
            assert_eq!(
                OptpfdPfor32Sbd.decode_superblocks(DOCS, sb, &enc),
                superblock_maxima(list, sb)
            );
        }
    }

    #[test]
    fn empty_and_singletons() {
        check(&[]);
        assert_eq!(OptpfdPfor32Sbd.encode(DOCS, 32, &[]).blocks, [0; 4]);
        check(&list([0]));
        check(&list([DOCS - 1]));
        // Count, last document 5, payload length 0.
        assert_eq!(write_positions(&list([5])), [1, 0, 0, 0, 5, 0]);
    }

    #[test]
    fn block_boundaries() {
        for n in [127, 128, 129, 257] {
            check(&list((0..n).map(|i| i * 37 + 3)));
        }
    }

    #[test]
    fn dense_run_and_one_large_gap() {
        check(&list(0..300));
        check(&list((0..60).chain(DOCS - 68..DOCS)));
        check(&list((0..200).chain([DOCS - 1])));
    }

    #[test]
    fn random_lists() {
        let mut seed = 17u32;
        let mut next = move || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 16
        };
        for round in 0..200 {
            let n = next() % 700;
            let spread = 1 << (round % 12);
            let mut doc = 0;
            let docs: Vec<u32> = (0..n)
                .map(|_| {
                    // Mostly small steps with an occasional jump (an exception).
                    let jump = if next() % 16 == 0 { next() % 8000 } else { 0 };
                    doc += 1 + next() % spread + jump;
                    doc
                })
                .collect();
            check(&list(docs));
        }
    }

    #[test]
    fn corrupted_gap_changes_the_decode() {
        // Eight stored gaps of 7: width 3, no exceptions.
        let mut enc = OptpfdPfor32Sbd.encode(DOCS, 32, &list((0..9).map(|i| i * 8 + 7)));
        // Count (4), last (1), length (1), PFD header (4), then the low bits.
        assert_eq!(&enc.blocks[4..8], &[71, 8, 3, 0]);
        enc.blocks[10] ^= 1;
        assert_eq!(
            positions(&enc.blocks).0,
            [6, 14, 22, 30, 38, 46, 54, 62, 71]
        );
    }
}
