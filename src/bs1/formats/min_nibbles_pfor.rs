//! Each term in the smaller of two searchable layouts: `sb_containers_nibbles_implied`
//! (positions in lists or bitmaps per superblock) or `pfor128_skip` (patched blocks of 128
//! postings with skip entries).
//!
//! Both levels hold exactly the bytes of the chosen format. The last byte of `superblocks` is
//! a tag that names it: 0 = `sb_containers_nibbles_implied`, 1 = `pfor128_skip`. As in
//! `mix1_t56_sbc`, the tag is at the end: all stored offsets count from the front, so the
//! existing readers work on the term's bytes in place. An empty term is 0 bytes at both levels.
//!
//! The choice compares the bytes of both levels together at the given superblock size, so a
//! term can have another layout at another size. A tie goes to the containers.

use super::pfor128_skip::Pfor128Skip;
use super::sb_containers_nibbles_implied::SbContainersNibblesImplied;
use crate::bs1::{Bs1Format, Encoded, Posting};

pub struct MinNibblesPfor;

/// Which layout a term uses. The numbers are the stored tags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Nibbles = 0,
    Pfor = 1,
}

impl Side {
    /// The side named by a stored tag.
    #[inline(always)]
    pub fn from_tag(tag: u8) -> Side {
        match tag {
            0 => Side::Nibbles,
            1 => Side::Pfor,
            _ => panic!("unknown layout tag {tag}"),
        }
    }

    fn of(enc: &Encoded) -> Side {
        // No bytes at all: an empty term, which either side decodes to nothing.
        enc.superblocks
            .last()
            .map_or(Side::Nibbles, |&tag| Side::from_tag(tag))
    }

    fn format(self) -> &'static dyn Bs1Format {
        match self {
            Side::Nibbles => &SbContainersNibblesImplied,
            Side::Pfor => &Pfor128Skip,
        }
    }
}

/// The side with fewer bytes in both levels together; the containers on a tie.
fn smaller(nibbles: &Encoded, pfor: &Encoded) -> Side {
    if pfor.total_bytes() < nibbles.total_bytes() {
        Side::Pfor
    } else {
        Side::Nibbles
    }
}

/// Appends the tag to a nonempty term's bytes.
fn tagged(side: Side, mut enc: Encoded) -> Encoded {
    enc.superblocks.push(side as u8);
    enc
}

/// Encodes a term with the given side, whatever its size (the reader tests use this).
#[cfg(test)]
pub(crate) fn encode_as(side: Side, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
    if postings.is_empty() {
        return Encoded::default();
    }
    tagged(side, side.format().encode(docs, sb, postings))
}

impl Bs1Format for MinNibblesPfor {
    fn name(&self) -> &'static str {
        "min_nibbles_pfor"
    }

    fn describe(&self) -> &'static str {
        "Each term is stored as sb_containers_nibbles_implied or as pfor128_skip, whichever has \
         fewer bytes in total; one tag byte per nonempty term says which."
    }

    fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        if postings.is_empty() {
            return Encoded::default();
        }
        let nibbles = Side::Nibbles.format().encode(docs, sb, postings);
        let pfor = Side::Pfor.format().encode(docs, sb, postings);
        match smaller(&nibbles, &pfor) {
            Side::Nibbles => tagged(Side::Nibbles, nibbles),
            Side::Pfor => tagged(Side::Pfor, pfor),
        }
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

    const DOCS: u32 = 1 << 20;

    /// `n` postings at random gaps of 1 to `2 * step - 1` (`step` on average), with random
    /// values of 1 to `max`. Ends early at the last document.
    fn random(n: usize, step: u32, max: u32) -> Vec<Posting> {
        let mut seed = 5u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 16
        };
        let (mut p, mut d) = (Vec::new(), 0);
        while p.len() < n {
            d += 1 + next() % (2 * step - 1);
            if d >= DOCS {
                break;
            }
            p.push((d, (next() % max + 1) as u8));
        }
        p
    }

    /// Encodes both ways, checks the choice, the bytes and the round trip, and returns the side
    /// and the two totals without a tag.
    fn check(sb: u32, p: &[Posting]) -> (Side, usize, usize) {
        let enc = MinNibblesPfor.encode(DOCS, sb, p);
        assert_eq!(
            check_roundtrip(&MinNibblesPfor, DOCS, sb, p, &enc),
            Check::Ok
        );
        let nibbles = SbContainersNibblesImplied.encode(DOCS, sb, p);
        let pfor = Pfor128Skip.encode(DOCS, sb, p);
        let (a, b) = (nibbles.total_bytes(), pfor.total_bytes());
        let (side, parent) = if b < a {
            (Side::Pfor, pfor)
        } else {
            (Side::Nibbles, nibbles)
        };
        assert_eq!(enc.total_bytes(), a.min(b) + 1);
        let (tag, rest) = enc.superblocks.split_last().unwrap();
        assert_eq!((*tag, rest), (side as u8, &parent.superblocks[..]));
        assert_eq!(enc.blocks, parent.blocks);
        (side, a, b)
    }

    #[test]
    fn the_winner_changes_with_density() {
        // Synthetic lists over all documents, one posting in `step` on average, values up to
        // 255. The containers win at one half and again when postings are rare.
        for sb in [32, 64, 128] {
            for (step, want) in [
                (1, Side::Pfor),
                (2, Side::Nibbles),
                (4, Side::Pfor),
                (16, Side::Pfor),
                (64, Side::Pfor),
                (256, Side::Nibbles),
                (1024, Side::Nibbles),
            ] {
                let (side, a, b) = check(sb, &random(usize::MAX, step, 255));
                assert_eq!(side, want, "sb {sb}, step {step}: {a} and {b} bytes");
            }
        }
    }

    #[test]
    fn the_winner_changes_with_length() {
        // The skip entry and the posting count make `pfor128_skip` lose on short lists, at any
        // density. `last` is the longest list up to 1,000 that the containers win.
        for step in [8, 64] {
            let wins = |n: &usize| check(64, &random(*n, step, 255)).0 == Side::Nibbles;
            let last = (1..=1000).filter(wins).max().unwrap();
            let first = (1..=1000).find(|n| !wins(n)).unwrap();
            println!("step {step}: containers up to {last}, first pfor win at {first}");
            assert!((16..64).contains(&last) && (16..64).contains(&first));
        }
    }

    #[test]
    fn a_tie_goes_to_the_containers() {
        let p: Vec<Posting> = (0..16).map(|i| (64 * i, 7)).collect();
        assert_eq!(check(64, &p), (Side::Nibbles, 77, 77));
    }

    #[test]
    fn empty_terms_take_no_bytes() {
        for docs in [0, DOCS] {
            for enc in [
                MinNibblesPfor.encode(docs, 64, &[]),
                encode_as(Side::Pfor, docs, 64, &[]),
            ] {
                assert_eq!(enc.total_bytes(), 0);
                assert_eq!(
                    check_roundtrip(&MinNibblesPfor, docs, 64, &[], &enc),
                    Check::Ok
                );
            }
        }
    }

    #[test]
    #[should_panic(expected = "unknown layout tag 2")]
    fn a_bad_tag_is_refused() {
        let mut enc = MinNibblesPfor.encode(DOCS, 64, &[(3, 9)]);
        *enc.superblocks.last_mut().unwrap() = 2;
        MinNibblesPfor.decode_blocks(DOCS, 64, &enc);
    }
}
