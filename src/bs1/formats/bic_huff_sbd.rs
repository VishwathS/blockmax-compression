//! `bic_pfor32_sbd` with the block values replaced by one Huffman code per term.
//!
//! A yardstick for value coders: there is no way to reach one value without
//! decoding the term's codes from the start.
//!
//! Value stream of a non-empty term (after the unchanged BIC positions):
//! - one byte `M`, the largest value;
//! - the code lengths of values `1..=M` as 4-bit numbers, two per byte (the
//!   lower value in the low nibble), 0 = value not used;
//! - one canonical Huffman code per posting, in posting order, first code bit
//!   first in an LSB-first bit stream, zero-padded to a byte.

use super::bic_vpack32_sbd::{BicVpack32Sbd, positions, write_positions};
use super::pef_vpack32;
use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};
use crate::lab::posting::BitWriter;

pub struct BicHuffSbd;
/// Longest allowed code, so that a length fits in 4 bits.
const LIMIT: usize = 15;

/// Optimal code lengths of at most `LIMIT` bits (package-merge).
/// `counts[v]` is how often value `v` occurs; unused values get length 0.
fn code_lengths(counts: &[u64; 256]) -> [u8; 256] {
    let mut lengths = [0u8; 256];
    // A "coin" is a weight plus the values it contains.
    let mut leaves: Vec<(u64, Vec<u8>)> = (0..=255u8)
        .filter(|&v| counts[usize::from(v)] != 0)
        .map(|v| (counts[usize::from(v)], vec![v]))
        .collect();
    // A lone value still needs one bit per posting.
    if leaves.len() == 1 {
        lengths[usize::from(leaves[0].1[0])] = 1;
        return lengths;
    }
    // Stable sort: equal weights stay in value order, so output is deterministic.
    leaves.sort_by_key(|leaf| leaf.0);
    let mut list = leaves.clone();
    for _ in 1..LIMIT {
        // Pair up neighbours (an odd last coin is dropped), then add fresh leaves.
        let mut next = leaves.clone();
        next.extend(list.as_chunks::<2>().0.iter().map(|pair| {
            let mut values = pair[0].1.clone();
            values.extend_from_slice(&pair[1].1);
            (pair[0].0 + pair[1].0, values)
        }));
        next.sort_by_key(|coin| coin.0);
        list = next;
    }
    // A value's length is the number of times it is in the cheapest 2n - 2 coins.
    let take = (2 * leaves.len()).saturating_sub(2);
    for (_, values) in &list[..take] {
        for &v in values {
            lengths[usize::from(v)] += 1;
        }
    }
    lengths
}

/// Canonical code of every used value, bit-reversed so that writing it
/// LSB-first puts the first code bit first.
fn codes(lengths: &[u8; 256]) -> [u16; 256] {
    let mut per_length = [0u16; LIMIT + 1];
    for &len in lengths {
        per_length[usize::from(len)] += 1;
    }
    per_length[0] = 0;
    // First code of each length: shorter codes come first.
    let mut next = [0u16; LIMIT + 1];
    let mut code = 0u16;
    for len in 1..=LIMIT {
        code = (code + per_length[len - 1]) << 1;
        next[len] = code;
    }
    let mut out = [0u16; 256];
    for (slot, &len) in out.iter_mut().zip(lengths) {
        if len != 0 {
            let len = usize::from(len);
            *slot = next[len].reverse_bits() >> (16 - len);
            next[len] += 1;
        }
    }
    out
}

fn write_values(list: &[Posting], out: &mut Vec<u8>) {
    if list.is_empty() {
        return;
    }
    let mut counts = [0u64; 256];
    for &(_, v) in list {
        counts[usize::from(v)] += 1;
    }
    let lengths = code_lengths(&counts);
    let codes = codes(&lengths);
    let max = list.iter().map(|p| p.1).max().unwrap();
    out.push(max);
    for pair in lengths[1..=usize::from(max)].chunks(2) {
        out.push(pair[0] | (pair.get(1).copied().unwrap_or(0) << 4));
    }
    let mut bits = BitWriter::default();
    for &(_, v) in list {
        let v = usize::from(v);
        bits.push(u64::from(codes[v]), usize::from(lengths[v]));
    }
    let mut remaining = bits.len.div_ceil(8);
    for word in &bits.words {
        let count = remaining.min(8);
        out.extend_from_slice(&word.to_le_bytes()[..count]);
        remaining -= count;
    }
}

fn read_values(docs: &[u32], bytes: &[u8]) -> Vec<Posting> {
    if docs.is_empty() {
        return Vec::new();
    }
    let max = usize::from(bytes[0]);
    let (packed, mut payload) = bytes[1..].split_at(max.div_ceil(2));
    let mut lengths = [0u8; 256];
    for (i, slot) in lengths[1..=max].iter_mut().enumerate() {
        *slot = (packed[i / 2] >> (4 * (i % 2))) & 15;
    }
    let codes = codes(&lengths);
    // Table indexed by the next `longest` stream bits: (value, code length).
    let longest = usize::from(*lengths.iter().max().unwrap());
    let mut table = vec![(0u8, 0u8); 1 << longest];
    for v in 1..=max {
        let len = lengths[v];
        if len != 0 {
            // Every index whose low `len` bits are this code decodes to `v`.
            for index in (usize::from(codes[v])..table.len()).step_by(1 << len) {
                table[index] = (v as u8, len);
            }
        }
    }
    let mask = (1u64 << longest) - 1;
    let mut pending = 0u64;
    let mut available = 0usize;
    docs.iter()
        .map(|&doc| {
            // Refill; past the end of the stream the missing bits read as zero.
            while available <= 56 {
                let Some((&byte, rest)) = payload.split_first() else {
                    break;
                };
                pending |= u64::from(byte) << available;
                available += 8;
                payload = rest;
            }
            let (v, len) = table[(pending & mask) as usize];
            pending >>= len;
            available = available.saturating_sub(usize::from(len));
            (doc, v)
        })
        .collect()
}

impl Bs1Format for BicHuffSbd {
    fn name(&self) -> &'static str {
        "bic_huff_sbd"
    }

    fn describe(&self) -> &'static str {
        "BIC positions in groups of 128 determine occupied superblocks. Block values use one length-limited Huffman code per term (no random access); superblock maxima are max-width packed."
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

    fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        BicVpack32Sbd.decode_superblocks(docs, sb, enc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bs1::formats::bic_pfor32_sbd::BicPfor32Sbd;

    const DOCS: u32 = 40_000;

    fn check(list: &[Posting]) {
        let reference = BicHuffSbd.encode(DOCS, 32, list);
        for sb in [32, 64, 128] {
            let enc = BicHuffSbd.encode(DOCS, sb, list);
            let base = BicPfor32Sbd.encode(DOCS, sb, list);
            let prefix = base.blocks.len() - positions(&base.blocks).1.len();
            assert_eq!(&enc.blocks[..prefix], &base.blocks[..prefix]);
            assert_eq!(enc.blocks, reference.blocks);
            assert_eq!(enc.superblocks, base.superblocks);
            assert_eq!(BicHuffSbd.decode_blocks(DOCS, sb, &enc), list);
            assert_eq!(
                BicHuffSbd.decode_superblocks(DOCS, sb, &enc),
                superblock_maxima(list, sb)
            );
        }
    }

    fn list_of(values: impl IntoIterator<Item = u8>) -> Vec<Posting> {
        (0..).zip(values).collect()
    }

    fn value_bytes(list: &[Posting]) -> Vec<u8> {
        let mut out = Vec::new();
        write_values(list, &mut out);
        out
    }

    /// Kraft sum in units of 2^-LIMIT; a complete code gives exactly 2^LIMIT.
    fn kraft(lengths: &[u8; 256]) -> u64 {
        lengths
            .iter()
            .filter(|&&l| l != 0)
            .map(|&l| 1 << (LIMIT - usize::from(l)))
            .sum()
    }

    #[test]
    fn empty_and_single_postings() {
        check(&[]);
        assert!(value_bytes(&[]).is_empty());
        check(&[(DOCS - 1, 1)]);
        check(&[(DOCS - 1, 255)]);
        assert_eq!(value_bytes(&[(0, 1)]), [1, 1, 0]);
        // M, 127 zero bytes, value 255 in the last low nibble, one code bit.
        let bytes = value_bytes(&[(0, 255)]);
        assert_eq!(bytes.len(), 1 + 128 + 1);
        assert_eq!((bytes[0], bytes[128], bytes[129]), (255, 1, 0));
    }

    #[test]
    fn one_distinct_value_many_times() {
        let list = list_of([3; 1000]);
        check(&list);
        assert_eq!(value_bytes(&list).len(), 1 + 2 + 125);
    }

    #[test]
    fn all_values_equally_often() {
        let list = list_of((0..255 * 8).map(|i| (i % 255 + 1) as u8));
        check(&list);
        let mut counts = [8u64; 256];
        counts[0] = 0;
        let lengths = code_lengths(&counts);
        assert_eq!(lengths.iter().filter(|&&l| l == 8).count(), 254);
        assert_eq!(lengths.iter().filter(|&&l| l == 7).count(), 1);
        assert_eq!(kraft(&lengths), 1 << LIMIT);
    }

    #[test]
    fn small_code_is_optimal_and_canonical() {
        let list = list_of([1, 2, 3, 3, 4, 4, 4, 4]);
        check(&list);
        // Lengths 3,3,2,1; canonical codes 110, 111, 10, 0 (first bit written first).
        assert_eq!(
            value_bytes(&list),
            [4, 0x33, 0x12, 0b0111_1011, 0b0000_0001]
        );
    }

    #[test]
    fn skewed_counts_hit_the_length_limit() {
        // Unlimited Huffman would need 19 bits for Fibonacci counts of 20 values.
        let mut counts = [0u64; 256];
        let (mut a, mut b) = (1, 1);
        for slot in &mut counts[1..=20] {
            *slot = a;
            (a, b) = (b, a + b);
        }
        let lengths = code_lengths(&counts);
        assert_eq!(lengths.iter().copied().max(), Some(15));
        assert_eq!(kraft(&lengths), 1 << LIMIT);
        let mut list = Vec::new();
        for v in 1..=20u8 {
            for _ in 0..counts[usize::from(v)] {
                list.push((list.len() as u32, v));
            }
        }
        assert!(list.len() < DOCS as usize);
        check(&list);
    }

    #[test]
    fn random_lists() {
        let mut seed = 17u32;
        for density in [1, 3, 9, 15] {
            let mut list = Vec::new();
            for d in 0..DOCS {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                if seed >> 28 < density {
                    // The minimum of two draws favours small values.
                    let v = ((seed >> 4) % 255).min((seed >> 12) % 255) + 1;
                    list.push((d, v as u8));
                }
            }
            check(&list);
            let mut counts = [0u64; 256];
            for &(_, v) in &list {
                counts[usize::from(v)] += 1;
            }
            assert_eq!(kraft(&code_lengths(&counts)), 1 << LIMIT);
        }
    }

    #[test]
    fn flipped_code_bit_changes_the_decode() {
        let list = list_of([1, 2, 3, 3, 4, 4, 4, 4]);
        let mut enc = BicHuffSbd.encode(DOCS, 32, &list);
        let first_code_byte = enc.blocks.len() - 2;
        enc.blocks[first_code_byte] ^= 1;
        assert_ne!(BicHuffSbd.decode_blocks(DOCS, 32, &enc), list);
    }
}
