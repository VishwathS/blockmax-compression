//! `mix1_t56_sbc` with a larger busy part: the busiest 5 % of terms as `t56_fdir` (fast), all
//! others as `sb_containers` (small).
//!
//! Only the cut-off differs. The stored bytes of a term, with the tag at the end of
//! `superblocks`, are those that `mix1_t56_sbc::encode_as` writes for its side, so that
//! format's decoders (which follow the tag alone) read them too.

use super::mix1_t56_sbc::{Mix1T56Sbc, Side, encode_as};
use crate::bs1::{Bs1Format, Encoded, Posting};
use crate::lab::query_traffic::{TOP_5, rank};

pub struct Mix5T56Sbc;

/// The side for a term at this place in the traffic order (`None`: not in the table).
fn side_for(rank: Option<usize>) -> Side {
    if rank.is_some_and(|r| r < TOP_5) {
        Side::T56
    } else {
        Side::Containers
    }
}

impl Bs1Format for Mix5T56Sbc {
    fn name(&self) -> &'static str {
        "mix5_t56_sbc"
    }

    fn describe(&self) -> &'static str {
        "The 1,432 terms that held-in queries use most are stored as t56_fdir and all others as \
         sb_containers; one tag byte per nonempty term says which."
    }

    fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        encode_as(side_for(rank(postings)), docs, sb, postings)
    }

    fn decode_blocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        Mix1T56Sbc.decode_blocks(docs, sb, enc)
    }

    fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        Mix1T56Sbc.decode_superblocks(docs, sb, enc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bs1::{Check, check_roundtrip};

    const DOCS: u32 = 70_001;

    fn lists() -> Vec<Vec<Posting>> {
        let every = |step: usize| -> Vec<Posting> {
            let docs = (0..DOCS).step_by(step);
            docs.map(|d| (d, (d % 255) as u8 + 1)).collect()
        };
        vec![
            vec![],
            vec![(0, 1)],
            vec![(DOCS - 1, 255)],
            every(1),
            every(7),
            every(901),
        ]
    }

    #[test]
    fn the_cut_off_is_the_busiest_1432_terms() {
        for busy in [0, 286, 287, 1431] {
            assert_eq!(side_for(Some(busy)), Side::T56);
        }
        for other in [Some(1432), Some(5727), None] {
            assert_eq!(side_for(other), Side::Containers);
        }
    }

    #[test]
    fn both_sides_round_trip() {
        for sb in [32, 64, 128] {
            for p in lists() {
                for side in [Side::Containers, Side::T56] {
                    let enc = encode_as(side, DOCS, sb, &p);
                    // The tag is there, and only an empty term has none.
                    let tag = (!p.is_empty()).then_some(side as u8);
                    assert_eq!(enc.superblocks.last().copied(), tag);
                    assert_eq!(check_roundtrip(&Mix5T56Sbc, DOCS, sb, &p, &enc), Check::Ok);
                }
            }
        }
    }

    #[test]
    fn unknown_terms_use_containers() {
        for p in lists() {
            let enc = Mix5T56Sbc.encode(DOCS, 64, &p);
            assert_eq!(enc, encode_as(Side::Containers, DOCS, 64, &p));
        }
    }
}
