//! One tag selects the smallest combined encoding for both levels of a term.

use crate::bs1::{Bs1Format, Encoded, Posting};

pub struct PerTermMin;

// Indices are stored on disk and must stay independent of the registry order.
const CANDIDATES: [&dyn Bs1Format; 8] = [
    &super::bic_vpack32_sbd::BicVpack32Sbd,
    &super::pef_vpack32_sbd_res::PefVpack32SbdRes,
    &super::pef_vpack32_sbd::PefVpack32Sbd,
    &super::pef_vpack32::PefVpack32,
    &super::pef::PefBoth,
    &super::sb_high_nibble::SbHighNibble,
    &super::t56_bitmap::T56Bitmap,
    &super::simdbp::Simdbp,
];

fn smallest(encodings: impl Iterator<Item = Encoded>) -> Encoded {
    // min_by_key keeps the first minimum and drops each loser immediately.
    let (tag, mut best) = encodings
        .enumerate()
        .min_by_key(|(_, enc)| enc.total_bytes())
        .expect("per_term_min requires a candidate");
    best.blocks.insert(0, tag as u8);
    best
}

fn unpack(enc: &Encoded) -> (&'static dyn Bs1Format, Encoded) {
    let (&tag, blocks) = enc.blocks.split_first().expect("per_term_min missing tag");
    let &format = CANDIDATES
        .get(tag as usize)
        .unwrap_or_else(|| panic!("per_term_min unknown tag {tag}"));
    (
        format,
        Encoded {
            blocks: blocks.to_vec(),
            superblocks: enc.superblocks.clone(),
        },
    )
}

impl Bs1Format for PerTermMin {
    fn name(&self) -> &'static str {
        "per_term_min"
    }

    fn describe(&self) -> &'static str {
        "A one-byte tag selects the smallest of eight formats for both levels of each term."
    }

    fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        smallest(
            CANDIDATES
                .iter()
                .map(|format| format.encode(docs, sb, postings)),
        )
    }

    fn decode_blocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        let (format, inner) = unpack(enc);
        format.decode_blocks(docs, sb, &inner)
    }

    fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        let (format, inner) = unpack(enc);
        format.decode_superblocks(docs, sb, &inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bs1::{Check, check_roundtrip};

    #[test]
    fn exact_minimum_and_roundtrip() {
        let docs = 4099;
        let mut seed = 42u32;
        let random = (0..docs)
            .filter_map(|doc| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 29 == 0).then_some((doc, (seed % 255 + 1) as u8))
            })
            .collect();
        for postings in [
            vec![],
            vec![(docs - 1, 255)],
            (31..331).map(|doc| (doc, 17)).collect(),
            (0..docs).step_by(37).map(|doc| (doc, 1)).collect(),
            random,
        ] {
            for sb in [32, 64, 128] {
                let enc = PerTermMin.encode(docs, sb, &postings);
                let candidates = CANDIDATES.map(|f| f.encode(docs, sb, &postings));
                let minimum = candidates.iter().map(Encoded::total_bytes).min().unwrap();
                let tag = candidates
                    .iter()
                    .position(|e| e.total_bytes() == minimum)
                    .unwrap();
                assert_eq!(enc.total_bytes(), minimum + 1);
                assert_eq!(enc.blocks[0] as usize, tag);
                assert_eq!(enc.blocks[1..], candidates[tag].blocks);
                assert_eq!(enc.superblocks, candidates[tag].superblocks);
                assert_eq!(
                    check_roundtrip(&PerTermMin, docs, sb, &postings, &enc),
                    Check::Ok
                );
            }
        }
    }

    #[test]
    fn first_equal_total_wins() {
        let first = Encoded {
            blocks: vec![8, 9],
            superblocks: vec![],
        };
        let second = Encoded {
            blocks: vec![7],
            superblocks: vec![6],
        };
        assert_eq!(smallest([first, second].into_iter()).blocks, [0, 8, 9]);
    }

    #[test]
    #[should_panic(expected = "per_term_min unknown tag 200")]
    fn unknown_tag() {
        PerTermMin.decode_blocks(
            100,
            32,
            &Encoded {
                blocks: vec![200],
                ..Encoded::default()
            },
        );
    }

    #[test]
    #[should_panic(expected = "per_term_min missing tag")]
    fn missing_tag() {
        PerTermMin.decode_superblocks(100, 32, &Encoded::default());
    }
}
