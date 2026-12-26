//! The busiest 1 % of terms as `t56_fdir` (fast), all others as `sb_containers` (small).
//!
//! Both levels hold exactly the bytes of the chosen format. The last byte of `superblocks`
//! is a tag that names it: 0 = `sb_containers`, 1 = `t56_fdir`. It is at the end because all
//! stored offsets count from the front and `t56_fdir` needs its 16-bit words at even
//! addresses. An empty term is 0 bytes at both levels and counts as `sb_containers`.
//!
//! Busy terms are recognised by `lab::query_traffic::rank`, in the encoder only.

use super::sb_containers::SbContainers;
use super::t56_fdir::T56Fdir;
use crate::bs1::{Bs1Format, Encoded, Posting};
use crate::lab::query_traffic::{TOP_1, rank};

pub struct Mix1T56Sbc;

/// Which layout a term uses. The numbers are the stored tags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Containers = 0,
    T56 = 1,
}

impl Side {
    /// The side named by a stored tag.
    pub fn from_tag(tag: u8) -> Side {
        match tag {
            0 => Side::Containers,
            1 => Side::T56,
            _ => panic!("unknown layout tag {tag}"),
        }
    }

    fn of(enc: &Encoded) -> Side {
        // No bytes at all: an empty term.
        enc.superblocks
            .last()
            .map_or(Side::Containers, |&tag| Side::from_tag(tag))
    }

    fn format(self) -> &'static dyn Bs1Format {
        match self {
            Side::Containers => &SbContainers,
            Side::T56 => &T56Fdir,
        }
    }
}

/// Encodes a term with the given side. Separate from the choice so that tests can reach the
/// `t56_fdir` side, which no synthetic list is chosen for.
pub fn encode_as(side: Side, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
    if postings.is_empty() {
        return Encoded::default();
    }
    let mut enc = side.format().encode(docs, sb, postings);
    enc.superblocks.push(side as u8);
    enc
}

impl Bs1Format for Mix1T56Sbc {
    fn name(&self) -> &'static str {
        "mix1_t56_sbc"
    }

    fn describe(&self) -> &'static str {
        "The 287 terms that held-in queries use most are stored as t56_fdir and all others as \
         sb_containers; one tag byte per nonempty term says which."
    }

    fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        let busy = rank(postings).is_some_and(|r| r < TOP_1);
        let side = if busy { Side::T56 } else { Side::Containers };
        encode_as(side, docs, sb, postings)
    }

    // Both decoders find everything from the front, so the extra last byte does not matter.
    fn decode_blocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        Side::of(enc).format().decode_blocks(docs, sb, enc)
    }

    fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        Side::of(enc).format().decode_superblocks(docs, sb, enc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bs1::{Check, check_roundtrip};

    const DOCS: u32 = 70_001;

    fn lists() -> Vec<Vec<Posting>> {
        let value = |d: u32| (d % 255) as u8 + 1;
        vec![
            vec![(0, 1)],
            vec![(DOCS - 1, 255)],
            (0..DOCS).map(|d| (d, value(d))).collect(),
            (0..DOCS).step_by(7).map(|d| (d, value(d))).collect(),
            (0..DOCS).step_by(901).map(|d| (d, value(d))).collect(),
        ]
    }

    #[test]
    fn both_sides_store_the_parent_bytes_and_a_tag() {
        for sb in [32, 64, 128] {
            for p in lists() {
                for side in [Side::Containers, Side::T56] {
                    let enc = encode_as(side, DOCS, sb, &p);
                    let parent = side.format().encode(DOCS, sb, &p);
                    let (tag, rest) = enc.superblocks.split_last().unwrap();
                    assert_eq!(*tag, side as u8);
                    assert_eq!(rest, parent.superblocks);
                    assert_eq!(enc.blocks, parent.blocks);
                    assert_eq!(check_roundtrip(&Mix1T56Sbc, DOCS, sb, &p, &enc), Check::Ok);
                }
            }
        }
    }

    #[test]
    fn empty_terms_take_no_bytes_on_either_side() {
        for docs in [0, DOCS] {
            for side in [Side::Containers, Side::T56] {
                let enc = encode_as(side, docs, 64, &[]);
                assert_eq!(enc.total_bytes(), 0);
                assert_eq!(check_roundtrip(&Mix1T56Sbc, docs, 64, &[], &enc), Check::Ok);
            }
        }
    }

    #[test]
    fn unknown_terms_use_containers() {
        for p in lists() {
            let enc = Mix1T56Sbc.encode(DOCS, 64, &p);
            assert_eq!(enc, encode_as(Side::Containers, DOCS, 64, &p));
        }
    }

    #[test]
    #[should_panic(expected = "unknown layout tag 2")]
    fn a_bad_tag_is_refused() {
        let mut enc = encode_as(Side::T56, DOCS, 64, &[(3, 9)]);
        *enc.superblocks.last_mut().unwrap() = 2;
        Mix1T56Sbc.decode_blocks(DOCS, 64, &enc);
    }
}
