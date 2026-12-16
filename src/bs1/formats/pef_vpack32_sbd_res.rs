//! PEF positions and 32-posting chunks of superblock maximum minus impact.
use super::{pef_vpack32, pef_vpack32_sbd::PefVpack32Sbd};
use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};
use crate::lab::{pef::PartitionedEf, posting::BitWriter};

pub struct PefVpack32SbdRes;

// Unlike raw impacts, a whole chunk of residuals can need zero bits.
fn write_residuals(values: &[u8], out: &mut Vec<u8>) {
    let chunks = values.chunks(32);
    let start = out.len();
    out.resize(start + chunks.len().div_ceil(2), 0);
    let mut payload = BitWriter::default();
    for (i, chunk) in chunks.enumerate() {
        let width = 8 - chunk.iter().max().unwrap().leading_zeros() as u8;
        out[start + i / 2] |= width << (4 * (i % 2));
        for &r in chunk {
            payload.push(u64::from(r), width as usize);
        }
    }
    out.extend(
        payload
            .words
            .into_iter()
            .flat_map(u64::to_le_bytes)
            .take(payload.len.div_ceil(8)),
    );
}

impl Bs1Format for PefVpack32SbdRes {
    fn name(&self) -> &'static str {
        "pef_vpack32_sbd_res"
    }
    fn describe(&self) -> &'static str {
        "PEF positions determine occupied superblocks. Pack maxima and residuals from those maxima in chunks of 32."
    }

    fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        let maxima = superblock_maxima(postings, sb);
        let mut enc = Encoded::default();
        pef_vpack32::write_values(&maxima, &mut enc.superblocks);
        let mut rank = 0;
        let (positions, residuals): (Vec<_>, Vec<_>) = postings
            .iter()
            .map(|&(doc, value)| {
                if doc / sb != maxima[rank].0 {
                    rank += 1;
                }
                (doc, maxima[rank].1 - value)
            })
            .unzip();
        let row =
            PartitionedEf::encode_postings(docs as usize, &positions, vec![0; positions.len()]);
        PartitionedEf::positions_to_bytes(&row, &mut enc.blocks);
        write_residuals(&residuals, &mut enc.blocks);
        enc
    }

    fn decode_blocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        let (mut positions, stream) =
            PartitionedEf::positions_from_bytes(docs as usize, &enc.blocks);
        let mut postings = pef_vpack32::read_values(&positions, stream);
        for doc in &mut positions {
            *doc /= sb;
        }
        positions.dedup();
        let maxima = pef_vpack32::read_values(&positions, &enc.superblocks);
        let mut rank = 0;
        for (doc, value) in &mut postings {
            if *doc / sb != maxima[rank].0 {
                rank += 1;
            }
            *value = maxima[rank].1 - *value;
        }
        postings
    }

    fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        PefVpack32Sbd.decode_superblocks(docs, sb, enc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pef_vpack32::PefVpack32;

    fn check(docs: u32, sb: u32, list: &[Posting]) -> Vec<u8> {
        let enc = PefVpack32SbdRes.encode(docs, sb, list);
        assert_eq!(PefVpack32SbdRes.decode_blocks(docs, sb, &enc), list);
        assert_eq!(
            PefVpack32SbdRes.decode_superblocks(docs, sb, &enc),
            superblock_maxima(list, sb)
        );
        assert_eq!(
            enc.superblocks,
            PefVpack32Sbd.encode(docs, sb, list).superblocks
        );
        let base = PefVpack32.encode(docs, sb, list);
        let (_, tail) = PartitionedEf::positions_from_bytes(docs as usize, &base.blocks);
        let prefix = base.blocks.len() - tail.len();
        assert_eq!(enc.blocks[..prefix], base.blocks[..prefix]);
        enc.blocks[prefix..].to_vec()
    }

    #[test]
    fn zero_widths() {
        assert!(check(65, 32, &[]).is_empty());
        assert_eq!(check(65, 32, &[(64, 255)]), [0]);
        let tied: Vec<_> = (0..97).map(|d| (d, (d / 32 + 1) as u8)).collect();
        assert_eq!(check(97, 32, &tied), [0, 0]);
        assert_eq!(check(99, 32, &[(0, 1), (98, 255)]), [0]);
    }

    #[test]
    fn one_superblock_and_chunk_boundaries() {
        assert_eq!(check(64, 64, &[(0, 1), (1, 255)]), [8, 254, 0]);
        for n in [31, 32, 33] {
            let list: Vec<_> = (0..n)
                .map(|d| (d, if d == 32 { 1 } else { 10 - (d % 4) as u8 }))
                .collect();
            let stream = check(64, 64, &list);
            assert_eq!(stream[0], if n == 33 { 0x42 } else { 2 });
            assert_eq!(stream[1], 0xe4);
            assert_eq!(stream.len(), if n == 33 { 10 } else { 9 });
        }
    }

    #[test]
    fn stored_maximum_controls_block_decode() {
        let mut enc = PefVpack32SbdRes.encode(64, 32, &[(1, 7), (2, 5)]);
        enc.superblocks[1] ^= 1;
        assert_eq!(
            PefVpack32SbdRes.decode_blocks(64, 32, &enc),
            [(1, 6), (2, 4)]
        );
    }

    #[test]
    fn random_terms() {
        let mut seed = 12345u32;
        for threshold in [1, 12, 128, 240] {
            let list: Vec<_> = (0..10003)
                .filter_map(|d| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    (seed >> 24 < threshold).then_some((d, (seed % 255 + 1) as u8))
                })
                .collect();
            for sb in [32, 64, 128] {
                check(10003, sb, &list);
            }
        }
    }
}
