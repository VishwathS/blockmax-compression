//! Array-or-bitmap containers per superblock (as in Roaring bitmaps), with stored
//! superblock numbers and raw one-byte values.
//!
//! A *chunk* is 256 consecutive superblocks; only chunks with a posting are stored.
//! All integers are little-endian. An empty term is 0 bytes at both levels.
//!
//! `superblocks`:
//! - u16: number of stored chunks;
//! - one 11-byte entry per chunk: u16 chunk number, u8 n - 1 (n = occupied superblocks
//!   in the chunk), u32 offset of its body in `superblocks`, u32 offset of its body in
//!   `blocks`;
//! - one body per chunk: the superblock numbers inside the chunk (n bytes if n < 32,
//!   else a 32-byte bitmap), then n maxima, then n bytes of (documents - 1).
//!
//! `blocks`: one body per chunk: one container per occupied superblock, then the raw
//! values of all the chunk's postings in document order. A container for k documents is
//! k offset bytes if k < sb/8, otherwise a bitmap of sb/8 bytes.

use crate::bs1::{Bs1Format, Encoded, Posting};

pub struct SbContainers;

/// Superblocks per chunk.
pub(crate) const CHUNK: u32 = 256;
/// Bytes of one chunk entry.
pub(crate) const ENTRY: usize = 11;
/// From this many occupied superblocks on, their numbers are a 32-byte bitmap.
const DENSE: usize = 32;

/// Appends the positions (each < 8 * `bytes`) as a bitmap, least significant bit first.
pub(crate) fn push_bitmap(out: &mut Vec<u8>, bytes: usize, positions: impl Iterator<Item = u32>) {
    let start = out.len();
    out.resize(start + bytes, 0);
    for p in positions {
        out[start + p as usize / 8] |= 1 << (p % 8);
    }
}

/// The positions of the set bits, in increasing order.
fn set_bits(bitmap: &[u8]) -> impl Iterator<Item = u8> + '_ {
    (0..bitmap.len() * 8)
        .filter(|&i| bitmap[i / 8] & (1 << (i % 8)) != 0)
        .map(|i| i as u8)
}

/// Bytes of the container that holds `k` documents.
pub(crate) fn container_len(k: usize, sb: u32) -> usize {
    k.min(sb as usize / 8)
}

/// One parsed chunk; the three slices have one item per occupied superblock.
pub(crate) struct Chunk<'a> {
    pub(crate) number: u32,
    /// Superblock numbers inside the chunk (decoded from the array or bitmap).
    pub(crate) locals: Vec<u8>,
    pub(crate) maxima: &'a [u8],
    /// Documents - 1 of each superblock.
    pub(crate) counts: &'a [u8],
    /// Offset of this chunk's body in `blocks`.
    pub(crate) blocks_at: usize,
}

/// The chunk entries (empty for an empty term).
pub(crate) fn entries(superblocks: &[u8]) -> &[[u8; ENTRY]] {
    if superblocks.is_empty() {
        return &[];
    }
    let count = usize::from(u16::from_le_bytes([superblocks[0], superblocks[1]]));
    superblocks[2..2 + count * ENTRY].as_chunks::<ENTRY>().0
}

pub(crate) fn parse_chunk<'a>(superblocks: &'a [u8], e: &[u8; ENTRY]) -> Chunk<'a> {
    let n = usize::from(e[2]) + 1;
    let at = u32::from_le_bytes([e[3], e[4], e[5], e[6]]) as usize;
    let body = &superblocks[at..];
    let (locals, rest) = if n < DENSE {
        (body[..n].to_vec(), &body[n..])
    } else {
        (set_bits(&body[..32]).collect(), &body[32..])
    };
    Chunk {
        number: u32::from(u16::from_le_bytes([e[0], e[1]])),
        locals,
        maxima: &rest[..n],
        counts: &rest[n..2 * n],
        blocks_at: u32::from_le_bytes([e[7], e[8], e[9], e[10]]) as usize,
    }
}

/// Appends the postings of one superblock: `origin` is its first document.
pub(crate) fn push_postings(
    out: &mut Vec<Posting>,
    origin: u32,
    sb: u32,
    container: &[u8],
    values: &[u8],
) {
    let docs = |p: u8| origin + u32::from(p);
    // An array is shorter than sb/8 bytes; a bitmap is exactly sb/8 bytes.
    if container.len() < sb as usize / 8 {
        out.extend(container.iter().zip(values).map(|(&p, &v)| (docs(p), v)));
    } else {
        out.extend(set_bits(container).zip(values).map(|(p, &v)| (docs(p), v)));
    }
}

/// Fetches one superblock through the chunk entries: its maximum and postings, or
/// `None` if it has no posting. No posting of another superblock is decoded.
pub fn read_superblock(sb: u32, enc: &Encoded, index: u32) -> Option<(u8, Vec<Posting>)> {
    let all = entries(&enc.superblocks);
    let found = all
        .binary_search_by_key(&(index / CHUNK), |e| {
            u32::from(u16::from_le_bytes([e[0], e[1]]))
        })
        .ok()?;
    let chunk = parse_chunk(&enc.superblocks, &all[found]);
    let rank = chunk.locals.binary_search(&((index % CHUNK) as u8)).ok()?;
    let size = |c: &u8| container_len(usize::from(*c) + 1, sb);
    let documents = |c: &u8| usize::from(*c) + 1;
    let container_at = chunk.blocks_at + chunk.counts[..rank].iter().map(size).sum::<usize>();
    // Values start after all containers of the chunk, so every count byte is needed.
    let values_at = chunk.blocks_at
        + chunk.counts.iter().map(size).sum::<usize>()
        + chunk.counts[..rank].iter().map(documents).sum::<usize>();
    let k = &chunk.counts[rank];
    let mut postings = Vec::with_capacity(documents(k));
    push_postings(
        &mut postings,
        index * sb,
        sb,
        &enc.blocks[container_at..container_at + size(k)],
        &enc.blocks[values_at..values_at + documents(k)],
    );
    Some((chunk.maxima[rank], postings))
}

impl Bs1Format for SbContainers {
    fn name(&self) -> &'static str {
        "sb_containers"
    }

    fn describe(&self) -> &'static str {
        "Each occupied superblock stores its documents as a position array or a bitmap, whichever \
         is smaller, plus raw one-byte values; superblock numbers, maxima and counts are stored \
         separately in chunks of 256 superblocks."
    }

    fn encode(&self, _: u32, sb: u32, postings: &[Posting]) -> Encoded {
        if postings.is_empty() {
            return Encoded::default();
        }
        let chunks: Vec<&[Posting]> = postings
            .chunk_by(|a, b| a.0 / sb / CHUNK == b.0 / sb / CHUNK)
            .collect();
        let count = u16::try_from(chunks.len()).expect("too many chunks for a u16 count");
        let mut blocks = Vec::new();
        let mut entries = Vec::with_capacity(chunks.len() * ENTRY);
        let mut bodies = Vec::new();
        let bodies_at = 2 + chunks.len() * ENTRY;
        let offset = |n: usize| u32::try_from(n).expect("offset exceeds u32").to_le_bytes();
        for chunk in chunks {
            let number = u16::try_from(chunk[0].0 / sb / CHUNK).expect("chunk number exceeds u16");
            let groups: Vec<&[Posting]> = chunk.chunk_by(|a, b| a.0 / sb == b.0 / sb).collect();
            entries.extend_from_slice(&number.to_le_bytes());
            entries.push((groups.len() - 1) as u8);
            entries.extend_from_slice(&offset(bodies_at + bodies.len()));
            entries.extend_from_slice(&offset(blocks.len()));

            let locals = groups.iter().map(|g| g[0].0 / sb % CHUNK);
            if groups.len() < DENSE {
                bodies.extend(locals.map(|l| l as u8));
            } else {
                push_bitmap(&mut bodies, 32, locals);
            }
            bodies.extend(groups.iter().map(|g| g.iter().map(|p| p.1).max().unwrap()));
            bodies.extend(groups.iter().map(|g| (g.len() - 1) as u8));

            for g in &groups {
                let positions = g.iter().map(|p| p.0 % sb);
                if g.len() < sb as usize / 8 {
                    blocks.extend(positions.map(|p| p as u8));
                } else {
                    push_bitmap(&mut blocks, sb as usize / 8, positions);
                }
            }
            blocks.extend(chunk.iter().map(|p| p.1));
        }
        let mut superblocks = Vec::with_capacity(bodies_at + bodies.len());
        superblocks.extend_from_slice(&count.to_le_bytes());
        superblocks.extend(entries);
        superblocks.extend(bodies);
        Encoded {
            blocks,
            superblocks,
        }
    }

    fn decode_blocks(&self, _: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        let mut out = Vec::new();
        for e in entries(&enc.superblocks) {
            let chunk = parse_chunk(&enc.superblocks, e);
            let size = |c: &u8| container_len(usize::from(*c) + 1, sb);
            let mut container_at = chunk.blocks_at;
            let mut values_at = chunk.blocks_at + chunk.counts.iter().map(size).sum::<usize>();
            for (&local, c) in chunk.locals.iter().zip(chunk.counts) {
                let k = usize::from(*c) + 1;
                push_postings(
                    &mut out,
                    (chunk.number * CHUNK + u32::from(local)) * sb,
                    sb,
                    &enc.blocks[container_at..container_at + size(c)],
                    &enc.blocks[values_at..values_at + k],
                );
                container_at += size(c);
                values_at += k;
            }
        }
        out
    }

    fn decode_superblocks(&self, _: u32, _: u32, enc: &Encoded) -> Vec<Posting> {
        let mut out = Vec::new();
        for e in entries(&enc.superblocks) {
            let chunk = parse_chunk(&enc.superblocks, e);
            for (&local, &max) in chunk.locals.iter().zip(chunk.maxima) {
                out.push((chunk.number * CHUNK + u32::from(local), max));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bs1::superblock_maxima;

    /// Expected (blocks, superblocks) lengths, computed from the postings alone.
    fn lengths(sb: u32, p: &[Posting]) -> (usize, usize) {
        if p.is_empty() {
            return (0, 0);
        }
        let blocks = p
            .chunk_by(|a, b| a.0 / sb == b.0 / sb)
            .map(|g| g.len().min(sb as usize / 8) + g.len())
            .sum();
        let superblocks = 2 + superblock_maxima(p, sb)
            .chunk_by(|a, b| a.0 / 256 == b.0 / 256)
            .map(|c| 11 + if c.len() < 32 { c.len() } else { 32 } + 2 * c.len())
            .sum::<usize>();
        (blocks, superblocks)
    }

    fn check(docs: u32, sb: u32, p: &[Posting]) -> Encoded {
        let enc = SbContainers.encode(docs, sb, p);
        assert_eq!((enc.blocks.len(), enc.superblocks.len()), lengths(sb, p));
        assert_eq!(SbContainers.decode_blocks(docs, sb, &enc), p);
        let maxima = superblock_maxima(p, sb);
        let without_blocks = Encoded {
            blocks: Vec::new(),
            superblocks: enc.superblocks.clone(),
        };
        assert_eq!(
            SbContainers.decode_superblocks(docs, sb, &without_blocks),
            maxima
        );
        for index in 0..docs.div_ceil(sb) {
            let expected = maxima.binary_search_by_key(&index, |m| m.0).ok().map(|i| {
                let postings = p.iter().copied().filter(|x| x.0 / sb == index).collect();
                (maxima[i].1, postings)
            });
            assert_eq!(read_superblock(sb, &enc, index), expected);
        }
        enc
    }

    fn value(d: u32) -> u8 {
        (d % 255) as u8 + 1
    }

    #[test]
    fn empty_and_single_postings() {
        for sb in [32, 64, 128] {
            check(0, sb, &[]);
            check(100_000, sb, &[]);
            check(100_000, sb, &[(0, 1)]);
            check(100_000, sb, &[(99_999, 255)]);
            check(100_000, sb, &[(0, 255), (99_999, 1)]);
        }
    }

    #[test]
    fn container_thresholds_and_short_last_superblock() {
        for sb in [32, 64, 128] {
            let limit = sb / 8;
            let mut p = Vec::new();
            for (i, k) in [limit - 1, limit, limit + 1, sb].into_iter().enumerate() {
                // Spread the positions up to the end of the superblock.
                let start = (i as u32 + 1) * sb - k;
                p.extend((start..start + k).map(|d| (d, value(d))));
            }
            check(4 * sb, sb, &p);
            // The last superblock holds only 3 documents.
            p.extend((4 * sb..4 * sb + 3).map(|d| (d, value(d))));
            check(4 * sb + 3, sb, &p);
        }
    }

    #[test]
    fn chunk_sizes_and_empty_chunks() {
        for sb in [32, 64, 128] {
            let mut p = Vec::new();
            // Chunks 0, 1, 2 and 6 hold 31, 32, 256 and 1 occupied superblocks.
            for (chunk, n) in [(0, 31), (1, 32), (2, 256), (6, 1)] {
                p.extend((0..n).map(|i| {
                    let index = chunk * 256 + if n == 256 { i } else { i * 8 + 7 };
                    let d = index * sb + i % sb;
                    (d, value(d))
                }));
            }
            check(7 * 256 * sb, sb, &p);
        }
    }

    #[test]
    fn random_densities() {
        let mut seed = 17u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 16
        };
        for sb in [32, 64, 128] {
            for percent in [1, 33, 90] {
                let docs = 70_001;
                let mut p = Vec::new();
                for d in 0..docs {
                    if next() % 100 < percent {
                        p.push((d, (next() % 255) as u8 + 1));
                    }
                }
                check(docs, sb, &p);
            }
        }
    }

    #[test]
    fn hand_written_bytes() {
        let p = [
            (1, 5),
            (3, 9),
            (32, 1),
            (33, 2),
            (34, 3),
            (35, 4),
            (8223, 200),
        ];
        let enc = check(10_000, 32, &p);
        #[rustfmt::skip]
        let superblocks = [
            2, 0, // two chunks
            0, 0, 1, 24, 0, 0, 0, 0, 0, 0, 0, // chunk 0: two superblocks
            1, 0, 0, 30, 0, 0, 0, 12, 0, 0, 0, // chunk 1: one superblock
            0, 1, 9, 4, 1, 3, // numbers, maxima, documents - 1
            0, 200, 0,
        ];
        #[rustfmt::skip]
        let blocks = [
            1, 3, // array
            0x0F, 0, 0, 0, // bitmap
            5, 9, 1, 2, 3, 4, // values
            31, 200,
        ];
        assert_eq!(enc.superblocks, superblocks);
        assert_eq!(enc.blocks, blocks);
    }
}
