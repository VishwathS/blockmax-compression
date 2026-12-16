//! Block-size-one (BS1) formats: the interface the frozen benchmark measures.
//!
//! FROZEN: this file is listed in `~/lsp-work/orch/FROZEN.sha256`. The overnight coder never
//! edits it. To add a format, write `src/bs1/formats/<name>.rs` and register it in
//! `src/bs1/formats/mod.rs` (that registry is the only shared file a new format touches).
//!
//! At block size one the "block level" is one value per document: a term's block maxes are
//! exactly its nonzero postings `(doc, impact)`. The "superblock level" holds, for every
//! span of `sb` consecutive documents, the largest impact in that span (zero if the term
//! has no posting there). A format stores both levels of one term as bytes.
//!
//! Rules the benchmark relies on (and checks where it can):
//! - Everything needed to decode is inside the two byte vectors of [`Encoded`]: headers,
//!   directories, offsets, widths, samples. The benchmark counts their exact lengths.
//!   The only inputs a decoder gets besides those bytes are `docs` and `sb`.
//! - No state shared between calls (no statics, caches, thread locals, files). The
//!   benchmark decodes each term only after encoding the next one, from a fresh copy.
//! - Decoding must reproduce every posting exactly (lossless).

pub mod formats;

/// One posting: (document id, impact). Impacts at the block level are 1..=255.
pub type Posting = (u32, u8);

/// A term's two levels, as stored bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Encoded {
    /// Document level (one value per document; only nonzero postings exist).
    pub blocks: Vec<u8>,
    /// Superblock level (one max per `sb` documents).
    pub superblocks: Vec<u8>,
}

impl Encoded {
    /// Exact stored bytes of this term, both levels.
    pub fn total_bytes(&self) -> usize {
        self.blocks.len() + self.superblocks.len()
    }
}

/// A block-size-one format. Implementations must be deterministic and stateless.
pub trait Bs1Format: Sync {
    /// Short unique name, `[a-z0-9_]+`, used on the benchmark command line and in results.tsv.
    fn name(&self) -> &'static str;

    /// One plain-language sentence describing the layout (printed in the benchmark summary).
    fn describe(&self) -> &'static str;

    /// Encodes one term. `postings` are sorted by document, unique, all impacts nonzero,
    /// every document `< docs`. `sb` is the superblock size (32, 64 or 128).
    fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded;

    /// Decodes the document level: every nonzero posting, sorted by document.
    fn decode_blocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting>;

    /// Decodes the superblock level as sparse pairs `(superblock index, max)` for every
    /// superblock with a nonzero max, sorted by index.
    fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting>;
}

/// Reference superblock maxima `(superblock index, max)` for nonzero superblocks,
/// computed from the postings. The benchmark compares every format against this.
pub fn superblock_maxima(postings: &[Posting], sb: u32) -> Vec<Posting> {
    postings
        .chunk_by(|a, b| a.0 / sb == b.0 / sb)
        .map(|g| (g[0].0 / sb, g.iter().map(|p| p.1).max().unwrap()))
        .collect()
}

/// Outcome of a round trip check of one term.
#[derive(Debug, PartialEq, Eq)]
pub enum Check {
    Ok,
    BlocksDiffer,
    SuperblocksDiffer,
}

/// Encodes nothing: compares decoded levels of `enc` with the reference values.
pub fn check_roundtrip(
    f: &dyn Bs1Format,
    docs: u32,
    sb: u32,
    postings: &[Posting],
    enc: &Encoded,
) -> Check {
    if f.decode_blocks(docs, sb, enc) != postings {
        return Check::BlocksDiffer;
    }
    if f.decode_superblocks(docs, sb, enc) != superblock_maxima(postings, sb) {
        return Check::SuperblocksDiffer;
    }
    Check::Ok
}
