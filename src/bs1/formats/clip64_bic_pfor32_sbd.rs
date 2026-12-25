//! Impact clipping: `bic_pfor32_sbd` with each term's list cut in two at [`CUT`].
//! The functions are generic over the cutoff so `clip128_bic_pfor32_sbd` shares them.
//!
//! `blocks` is: u32 byte length of the first list; the first list (every posting, value
//! `min(v, CUT) - 1`); the second list (only postings with `v > CUT`, value `v - CUT - 1`).
//! Both lists use BIC positions and patched 32-value chunks. The superblock level is the
//! same bytes as `bic_pfor32_sbd`.

use super::bic_pfor32_sbd::{read_values, write_values};
use super::bic_vpack32_sbd::{positions, write_positions};
use super::pef_vpack32;
use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};

pub struct Clip64BicPfor32Sbd;

/// Largest value the first list can hold in this format.
const CUT: u8 = 64;

/// Splits the block bytes into the first and second list.
fn split(blocks: &[u8]) -> (&[u8], &[u8]) {
    let (len, rest) = blocks.split_at(4);
    rest.split_at(u32::from_le_bytes(len.try_into().unwrap()) as usize)
}

/// Positions followed by values: one complete list.
fn write_list(list: &[Posting], out: &mut Vec<u8>) {
    out.extend_from_slice(&write_positions(list));
    write_values(list, out);
}

fn read_list(bytes: &[u8]) -> Vec<Posting> {
    let (docs, values) = positions(bytes);
    read_values(&docs, values)
}

pub(super) fn encode<const CUT: u8>(sb: u32, postings: &[Posting]) -> Encoded {
    let capped: Vec<Posting> = postings.iter().map(|&(d, v)| (d, v.min(CUT) - 1)).collect();
    let above: Vec<Posting> = postings
        .iter()
        .filter(|p| p.1 > CUT)
        .map(|&(d, v)| (d, v - CUT - 1))
        .collect();

    // Reserve four bytes for the first list's length and fill them in afterwards.
    let mut blocks = vec![0; 4];
    write_list(&capped, &mut blocks);
    let len = (blocks.len() - 4) as u32;
    blocks[..4].copy_from_slice(&len.to_le_bytes());
    write_list(&above, &mut blocks);

    let mut superblocks = Vec::new();
    pef_vpack32::write_values(&superblock_maxima(postings, sb), &mut superblocks);
    Encoded {
        blocks,
        superblocks,
    }
}

/// Returns an empty list if the two lists contradict each other.
pub(super) fn decode_blocks<const CUT: u8>(enc: &Encoded) -> Vec<Posting> {
    let (first, second) = split(&enc.blocks);
    let mut out = read_list(first);
    let above = read_list(second);
    // Both lists are sorted by document, so one forward walk finds every match.
    let mut i = 0;
    for &(doc, excess) in &above {
        while i < out.len() && out[i].0 < doc {
            i += 1;
        }
        // The first list must have this document, stored at the cap (CUT - 1).
        if out.get(i) != Some(&(doc, CUT - 1)) {
            return Vec::new();
        }
        let Some(value) = excess.checked_add(CUT) else {
            return Vec::new();
        };
        // `value` is now one below the real value, like the rest of the list.
        out[i].1 = value;
        i += 1;
    }
    // Undo the "minus one" of the stored values.
    for p in &mut out {
        let Some(value) = p.1.checked_add(1) else {
            return Vec::new();
        };
        p.1 = value;
    }
    out
}

/// The same for every cutoff: superblock numbers come from the first list.
pub(super) fn decode_superblocks(sb: u32, enc: &Encoded) -> Vec<Posting> {
    let (mut docs, _) = positions(split(&enc.blocks).0);
    for doc in &mut docs {
        *doc /= sb;
    }
    docs.dedup();
    pef_vpack32::read_values(&docs, &enc.superblocks)
}

impl Bs1Format for Clip64BicPfor32Sbd {
    fn name(&self) -> &'static str {
        "clip64_bic_pfor32_sbd"
    }

    fn describe(&self) -> &'static str {
        "Each list is cut at 64: all documents with capped values, then the documents above 64 with the excess, both as BIC positions and patched 32-value chunks. Superblocks as in bic_pfor32_sbd."
    }

    fn encode(&self, _docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        encode::<CUT>(sb, postings)
    }

    fn decode_blocks(&self, _docs: u32, _sb: u32, enc: &Encoded) -> Vec<Posting> {
        decode_blocks::<CUT>(enc)
    }

    fn decode_superblocks(&self, _docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        decode_superblocks(sb, enc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bs1::formats::bic_pfor32_sbd::BicPfor32Sbd;

    const DOCS: u32 = 16387;

    fn check(list: &[Posting]) {
        for sb in [32, 64, 128] {
            let enc = Clip64BicPfor32Sbd.encode(DOCS, sb, list);
            assert_eq!(enc.blocks, Clip64BicPfor32Sbd.encode(DOCS, 32, list).blocks);
            assert_eq!(
                enc.superblocks,
                BicPfor32Sbd.encode(DOCS, sb, list).superblocks
            );
            assert_eq!(Clip64BicPfor32Sbd.decode_blocks(DOCS, sb, &enc), list);
            assert_eq!(
                Clip64BicPfor32Sbd.decode_superblocks(DOCS, sb, &enc),
                superblock_maxima(list, sb)
            );
        }
    }

    /// Number of postings in the second list.
    fn above_count(list: &[Posting]) -> u32 {
        let enc = Clip64BicPfor32Sbd.encode(DOCS, 64, list);
        positions(split(&enc.blocks).1).0.len() as u32
    }

    #[test]
    fn empty_and_values_around_the_cut() {
        check(&[]);
        for v in [1, 63, 64, 65, 255] {
            check(&[(DOCS - 1, v)]);
            assert_eq!(above_count(&[(DOCS - 1, v)]), u32::from(v > 64));
        }
    }

    #[test]
    fn second_list_empty_or_full() {
        let low: Vec<_> = (0..500).map(|d| (d * 3, (d % 64 + 1) as u8)).collect();
        check(&low);
        assert_eq!(above_count(&low), 0);
        let high: Vec<_> = (0..500).map(|d| (d * 3, (d % 191 + 65) as u8)).collect();
        check(&high);
        assert_eq!(above_count(&high), 500);
    }

    #[test]
    fn random_postings() {
        let mut seed = 17u32;
        let mut list = Vec::new();
        for d in 0..DOCS {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            if seed >> 28 < 3 {
                list.push((d, ((seed >> 8) % 255 + 1) as u8));
            }
        }
        check(&list);
    }

    #[test]
    fn corrupted_second_list_value_changes_the_decode() {
        let list = [(5, 255)];
        let mut enc = Clip64BicPfor32Sbd.encode(DOCS, 64, &list);
        // The last byte is the only second-list value: 255 - 65 = 190.
        assert_eq!(enc.blocks.last(), Some(&190));
        *enc.blocks.last_mut().unwrap() -= 1;
        assert_eq!(Clip64BicPfor32Sbd.decode_blocks(DOCS, 64, &enc), [(5, 254)]);
        // An amount that would give a value above 255 is rejected.
        *enc.blocks.last_mut().unwrap() = 191;
        assert_eq!(Clip64BicPfor32Sbd.decode_blocks(DOCS, 64, &enc), []);
    }

    /// Bytes taken from the encoder before it was made generic over the cutoff.
    #[test]
    fn golden_bytes() {
        let list = [(3, 1), (10, 64), (11, 65), (500, 255)];
        let enc = Clip64BicPfor32Sbd.encode(DOCS, 64, &list);
        let expected: &[u8] = &[
            14, 0, 0, 0, 4, 0, 0, 0, 244, 3, 3, 9, 6, 0, 6, 192, 255, 255, 2, 0, 0, 0, 244, 3, 2,
            11, 0, 16, 193, 23,
        ];
        assert_eq!(enc.blocks, expected);
    }

    #[test]
    fn contradicting_lists_decode_to_nothing() {
        // `first` holds capped values minus one; the second list names `doc`.
        let decode = |first: &[Posting], doc: u32| {
            let mut bytes = Vec::new();
            write_list(first, &mut bytes);
            let mut blocks = (bytes.len() as u32).to_le_bytes().to_vec();
            blocks.extend(bytes);
            write_list(&[(doc, 0)], &mut blocks);
            let enc = Encoded {
                blocks,
                superblocks: Vec::new(),
            };
            Clip64BicPfor32Sbd.decode_blocks(DOCS, 64, &enc)
        };
        assert_eq!(decode(&[(7, 63)], 7), [(7, 65)]);
        assert_eq!(decode(&[(7, 62)], 7), []);
        assert_eq!(decode(&[(7, 63)], 6), []);
        assert_eq!(decode(&[(7, 63)], 8), []);
    }
}
