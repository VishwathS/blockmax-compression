//! Which terms queries use most, for formats that treat busy terms differently.
//!
//! `Bs1Format::encode` gets a term's postings but not its number, so a term is recognised by
//! a hash of its postings. `query_traffic.bin` holds the hashes of the 5,728 busiest terms of
//! bp_spladev3 (little-endian u64, busiest first). It is written by
//! `examples/query_traffic.rs` from the held-in dev queries only (the lower half of the
//! query ids), with the same rule and the same term sets as the earlier mix runs
//! (`~/lsp-work/checkpoints/L2.md`).
//!
//! Only an encoder may call [`rank`]. A decoder has no postings yet, so a format must store
//! its choice in the term's own bytes, where the benchmark counts it.

use crate::bs1::Posting;

/// Number of terms in the busiest 1 %, 5 % and 20 % of all 28,638 terms.
pub const TOP_1: usize = 287;
pub const TOP_5: usize = 1432;
pub const TOP_20: usize = 5728;

static TABLE: &[u8] = include_bytes!("query_traffic.bin");

/// Hash of a term's posting count and postings (FNV-1a over whole words).
pub fn fingerprint(postings: &[Posting]) -> u64 {
    let mix = |h: u64, x: u64| (h ^ x).wrapping_mul(0x100000001b3);
    let start = mix(0xcbf29ce484222325, postings.len() as u64);
    postings.iter().fold(start, |h, &(doc, value)| {
        mix(h, u64::from(doc) << 8 | u64::from(value))
    })
}

/// Place of the term in the traffic order, 0 = busiest. `None` outside the busiest 20 %, and
/// for every term of another collection (so for all synthetic test lists).
/// A term is in the busiest 5 % if `rank(postings).is_some_and(|r| r < TOP_5)`.
pub fn rank(postings: &[Posting]) -> Option<usize> {
    let wanted = fingerprint(postings).to_le_bytes();
    TABLE.as_chunks::<8>().0.iter().position(|f| *f == wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_complete_and_has_no_duplicates() {
        let (rows, rest) = TABLE.as_chunks::<8>();
        assert!(rest.is_empty());
        assert_eq!(rows.len(), TOP_20);
        let distinct: std::collections::HashSet<_> = rows.iter().collect();
        assert_eq!(distinct.len(), TOP_20);
    }

    #[test]
    fn unknown_terms_have_no_rank() {
        assert_eq!(rank(&[]), None);
        assert_eq!(rank(&[(3, 7), (9, 1)]), None);
    }

    #[test]
    fn fingerprint_sees_every_posting() {
        let a = [(3, 7), (9, 1), (12, 4)];
        for b in [[(3, 7), (9, 2), (12, 4)], [(3, 7), (10, 1), (12, 4)]] {
            assert_ne!(fingerprint(&a), fingerprint(&b));
        }
        assert_ne!(fingerprint(&a), fingerprint(&a[..2]));
    }
}
