//! Full PEF maxima predict each posting's high nibble. Each stream starts on a
//! byte boundary, with the first posting in the least significant bits.

use super::pef::PefBoth;
use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};
use crate::lab::pef::PartitionedEf;

pub struct SbHighNibble;

fn nibble(bytes: &[u8], i: usize) -> u8 {
    (bytes[i / 2] >> (4 * (i % 2))) & 15
}

// Both passes visit documents in order, skipping empty superblocks.
fn predictor(maxima: &[Posting], sb: u32) -> impl FnMut(u32) -> u8 + '_ {
    let mut index = 0;
    move |doc| {
        let slot = doc / sb;
        while maxima[index].0 < slot {
            index += 1;
        }
        maxima[index].1 >> 4
    }
}

impl Bs1Format for SbHighNibble {
    fn name(&self) -> &'static str {
        "sb_high_nibble"
    }
    fn describe(&self) -> &'static str {
        "PEF positions and full superblock maxima with packed low nibbles, flags and replacement high nibbles."
    }

    fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        let maxima = superblock_maxima(postings, sb);
        let (slots, values) = maxima.iter().copied().unzip::<_, _, Vec<_>, Vec<_>>();
        let mut superblocks = Vec::new();
        PartitionedEf::to_bytes(
            &PartitionedEf::encode_postings(docs.div_ceil(sb) as usize, &slots, values),
            &mut superblocks,
        );

        let (positions, values): (Vec<_>, Vec<_>) = postings.iter().copied().unzip();
        let mut blocks = Vec::new();
        PartitionedEf::positions_to_bytes(
            &PartitionedEf::encode_postings(docs as usize, &positions, values),
            &mut blocks,
        );
        let lows = blocks.len();
        let flags = lows + postings.len().div_ceil(2);
        blocks.resize(flags + postings.len().div_ceil(8), 0);
        let mut predict = predictor(&maxima, sb);
        let mut corrections = 0;
        for (i, &(doc, value)) in postings.iter().enumerate() {
            blocks[lows + i / 2] |= (value & 15) << (4 * (i % 2));
            let high = value >> 4;
            if high != predict(doc) {
                blocks[flags + i / 8] |= 1 << (i % 8);
                if corrections % 2 == 0 {
                    blocks.push(high);
                } else {
                    *blocks.last_mut().unwrap() |= high << 4;
                }
                corrections += 1;
            }
        }
        Encoded {
            blocks,
            superblocks,
        }
    }

    fn decode_blocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        let maxima = self.decode_superblocks(docs, sb, enc);
        let mut predict = predictor(&maxima, sb);
        let (positions, streams) = PartitionedEf::positions_from_bytes(docs as usize, &enc.blocks);
        let (lows, rest) = streams.split_at(positions.len().div_ceil(2));
        let (flags, highs) = rest.split_at(positions.len().div_ceil(8));
        let mut correction = 0;
        positions
            .into_iter()
            .enumerate()
            .map(|(i, doc)| {
                let high = if flags[i / 8] & (1 << (i % 8)) == 0 {
                    predict(doc)
                } else {
                    let high = nibble(highs, correction);
                    correction += 1;
                    high
                };
                (doc, (high << 4) | nibble(lows, i))
            })
            .collect()
    }

    fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        PefBoth.decode_superblocks(docs, sb, enc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(term: &[Posting], expected: &[u8]) {
        for sb in [32, 64, 128] {
            let reference = PefBoth.encode(259, sb, term);
            let enc = SbHighNibble.encode(259, sb, term);
            assert_eq!(enc.superblocks, reference.superblocks);
            let prefix = reference.blocks.len() - term.len();
            assert_eq!(enc.blocks[..prefix], reference.blocks[..prefix]);
            assert_eq!(&enc.blocks[prefix..], expected);
            assert_eq!(SbHighNibble.decode_blocks(259, sb, &enc), term);
        }
    }

    #[test]
    fn zero_flags_and_partial_final_superblock() {
        check(&[], &[]);
        check(&[(0, 1), (1, 15), (258, 16)], &[0xf1, 0, 0]);
    }

    #[test]
    fn three_flags_across_two_bytes_and_odd_nibble_counts() {
        let term = [
            (0, 1),
            (1, 0x21),
            (2, 255),
            (3, 240),
            (4, 241),
            (5, 242),
            (6, 243),
            (7, 244),
            (8, 0x35),
        ];
        check(&term, &[0x11, 0x0f, 0x21, 0x43, 5, 3, 1, 0x20, 3]);
    }
}
