//! Binary interpolative positions in independently skippable 128-posting blocks.
//! Occupied superblocks follow from positions, so only maxima need storage.

use super::pef_vpack32;
use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};
use crate::lab::posting::BitWriter;

pub struct BicVpack32Sbd;
const BLOCK: usize = 128;

pub(super) fn write_varint(mut x: u32, out: &mut Vec<u8>) {
    while x >= 128 {
        out.push(x as u8 | 128);
        x >>= 7;
    }
    out.push(x as u8);
}

pub(super) fn read_varint(input: &mut &[u8]) -> u32 {
    let mut x = 0;
    let mut shift = 0;
    loop {
        let byte = input[0];
        *input = &input[1..];
        x |= u32::from(byte & 127) << shift;
        if byte < 128 {
            return x;
        }
        shift += 7;
    }
}

// In [lo, end), the midpoint has (end - lo - len) + 1 choices.
// The bit length of the largest offset is ceil(log2(choices)).
fn width(lo: u32, end: u32, len: usize) -> usize {
    (32 - (end - lo - len as u32).leading_zeros()) as usize
}

fn encode_bic(list: &[Posting], lo: u32, end: u32, bits: &mut BitWriter) {
    if list.is_empty() || end - lo == list.len() as u32 {
        return;
    }
    let m = list.len() / 2;
    let x = list[m].0;
    bits.push(u64::from(x - lo - m as u32), width(lo, end, list.len()));
    encode_bic(&list[..m], lo, x, bits);
    encode_bic(&list[m + 1..], x + 1, end, bits);
}

pub(super) struct Reader<'a> {
    bytes: &'a [u8],
    pending: u64,
    available: usize,
}

impl<'a> Reader<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            pending: 0,
            available: 0,
        }
    }

    pub(super) fn read(&mut self, width: usize) -> u32 {
        while self.available < width {
            self.pending |= u64::from(self.bytes[0]) << self.available;
            self.bytes = &self.bytes[1..];
            self.available += 8;
        }
        let x = self.pending & ((1u64 << width) - 1);
        self.pending >>= width;
        self.available -= width;
        x as u32
    }
}

pub(super) fn decode_bic(list: &mut [u32], lo: u32, end: u32, bits: &mut Reader<'_>) {
    if list.is_empty() {
        return;
    }
    if end - lo == list.len() as u32 {
        for (slot, doc) in list.iter_mut().zip(lo..end) {
            *slot = doc;
        }
        return;
    }
    let m = list.len() / 2;
    let x = lo + m as u32 + bits.read(width(lo, end, list.len()));
    list[m] = x;
    decode_bic(&mut list[..m], lo, x, bits);
    decode_bic(&mut list[m + 1..], x + 1, end, bits);
}

pub(super) fn positions(mut bytes: &[u8]) -> (Vec<u32>, &[u8]) {
    let n = u32::from_le_bytes(bytes[..4].try_into().unwrap());
    bytes = &bytes[4..];
    let mut docs = vec![0; n as usize];
    let mut lo = 0;
    for chunk in docs.chunks_mut(BLOCK) {
        let (last, prefix) = chunk.split_last_mut().unwrap();
        *last = lo + read_varint(&mut bytes);
        let len = read_varint(&mut bytes) as usize;
        let (payload, rest) = bytes.split_at(len);
        bytes = rest;
        let mut bits = Reader::new(payload);
        decode_bic(prefix, lo, *last, &mut bits);
        lo = *last + 1;
    }
    (docs, bytes)
}

pub(super) fn write_positions(postings: &[Posting]) -> Vec<u8> {
    let mut blocks = (postings.len() as u32).to_le_bytes().to_vec();
    let mut bits = BitWriter::default();
    let mut lo = 0;
    for chunk in postings.chunks(BLOCK) {
        let (&(last, _), prefix) = chunk.split_last().unwrap();
        bits.words.clear();
        bits.len = 0;
        encode_bic(prefix, lo, last, &mut bits);
        write_varint(last - lo, &mut blocks);
        let mut remaining = bits.len.div_ceil(8);
        write_varint(remaining as u32, &mut blocks);
        for word in &bits.words {
            let count = remaining.min(8);
            blocks.extend_from_slice(&word.to_le_bytes()[..count]);
            remaining -= count;
        }
        lo = last + 1;
    }
    blocks
}

impl Bs1Format for BicVpack32Sbd {
    fn name(&self) -> &'static str {
        "bic_vpack32_sbd"
    }

    fn describe(&self) -> &'static str {
        "BIC positions in blocks of 128 determine occupied superblocks. Both levels pack values in chunks of 32."
    }

    fn encode(&self, _docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        let mut blocks = write_positions(postings);
        pef_vpack32::write_values(postings, &mut blocks);
        let mut superblocks = Vec::new();
        pef_vpack32::write_values(&superblock_maxima(postings, sb), &mut superblocks);
        Encoded {
            blocks,
            superblocks,
        }
    }

    fn decode_blocks(&self, _docs: u32, _sb: u32, enc: &Encoded) -> Vec<Posting> {
        let (docs, values) = positions(&enc.blocks);
        pef_vpack32::read_values(&docs, values)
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
    use super::*;
    use crate::bs1::formats::pef_vpack32_sbd::PefVpack32Sbd;
    use crate::lab::pef::PartitionedEf;

    const DOCS: u32 = 16387;

    fn check(list: &[Posting]) {
        let reference = BicVpack32Sbd.encode(DOCS, 32, list);
        for sb in [32, 64, 128] {
            let enc = BicVpack32Sbd.encode(DOCS, sb, list);
            let baseline = PefVpack32Sbd.encode(DOCS, sb, list);
            assert_eq!(enc.blocks, reference.blocks);
            assert_eq!(enc.superblocks, baseline.superblocks);
            let (_, values) = PartitionedEf::positions_from_bytes(DOCS as usize, &baseline.blocks);
            assert_eq!(positions(&enc.blocks).1, values);
            assert_eq!(BicVpack32Sbd.decode_blocks(DOCS, sb, &enc), list);
            assert_eq!(
                BicVpack32Sbd.decode_superblocks(DOCS, sb, &enc),
                superblock_maxima(list, sb)
            );
        }
    }

    #[test]
    fn empty_and_singletons() {
        check(&[]);
        assert_eq!(BicVpack32Sbd.encode(DOCS, 32, &[]).blocks, [0; 4]);
        check(&[(0, 1)]);
        check(&[(DOCS - 1, 255)]);
    }

    #[test]
    fn strided_and_block_boundaries() {
        let list: Vec<_> = (0..DOCS)
            .step_by(37)
            .map(|d| (d, (d % 255 + 1) as u8))
            .collect();
        for n in [127, 128, 129, 256, 257, list.len()] {
            check(&list[..n]);
        }
    }

    #[test]
    fn consecutive_blocks_have_no_payload() {
        let list: Vec<_> = (0..300).map(|d| (d, 7)).collect();
        check(&list);
        let enc = BicVpack32Sbd.encode(DOCS, 64, &list);
        assert_eq!(&enc.blocks[4..10], &[127, 0, 127, 0, 43, 0]);
    }

    #[test]
    fn random_documents() {
        let mut seed = 17u32;
        let mut list = Vec::new();
        for d in 0..DOCS {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            if seed >> 3 < (1 << 26) {
                list.push((d, (seed % 255 + 1) as u8));
            }
        }
        check(&list);
    }

    #[test]
    fn midpoint_order_and_payload_bit() {
        // Last doc 10 leaves [0,9] for {3,4,9}. Offsets in preorder:
        // 4-1=3 (3 bits), 3-0=3 (2 bits), 9-5=4 (3 bits), LSB first.
        let mut enc = BicVpack32Sbd.encode(DOCS, 32, &[(3, 1), (4, 2), (9, 3), (10, 4)]);
        assert_eq!(&enc.blocks[4..7], &[10, 1, 0b1001_1011]);
        assert_eq!(positions(&enc.blocks).0, [3, 4, 9, 10]);
        enc.blocks[6] ^= 1 << 3;
        assert_eq!(positions(&enc.blocks).0, [2, 4, 9, 10]);
    }
}
