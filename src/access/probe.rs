//! The only door between a reader and a term's stored bytes.
//!
//! The byte slices are private to this module, so a reader cannot look at a stored byte
//! without the range being logged. The lengths of the two levels are free: search gets them
//! from the term dictionary, which every format leaves out of its size.

use std::ops::Range;

use crate::bs1::Encoded;

/// Which of a term's two byte vectors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Documents,
    Superblocks,
}

/// Things a reader decoded, including those it then threw away.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Items {
    /// Document or superblock numbers.
    pub positions: u64,
    /// Values, residuals and superblock maxima (zeros included where a layout produces them).
    pub impacts: u64,
    /// Group widths, offsets, counts, and entries looked at by a search in a directory.
    pub directory: u64,
}

/// What some reads cost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cost {
    /// Distinct stored bytes.
    pub bytes: u64,
    /// Touched ranges with more than [`GAP`] untouched bytes between them.
    pub regions: u64,
    pub items: Items,
}

impl Cost {
    pub fn add(&mut self, o: &Cost) {
        self.bytes += o.bytes;
        self.regions += o.regions;
        self.items.positions += o.items.positions;
        self.items.impacts += o.items.impacts;
        self.items.directory += o.items.directory;
    }
}

/// Two touched ranges at most this many bytes apart count as one region.
pub const GAP: u64 = 64;

pub struct Probe<'a> {
    documents: &'a [u8],
    superblocks: &'a [u8],
    log: Vec<(u64, u64)>,
    pub items: Items,
}

impl<'a> Probe<'a> {
    pub fn new(enc: &'a Encoded) -> Self {
        Self {
            documents: &enc.blocks,
            superblocks: &enc.superblocks,
            log: Vec::new(),
            items: Items::default(),
        }
    }

    pub fn len(&self, level: Level) -> usize {
        self.bytes(level).len()
    }

    fn bytes(&self, level: Level) -> &'a [u8] {
        match level {
            Level::Documents => self.documents,
            Level::Superblocks => self.superblocks,
        }
    }

    /// Reads a byte range and logs it.
    pub fn get(&mut self, level: Level, range: Range<usize>) -> &'a [u8] {
        let slice = &self.bytes(level)[range.clone()];
        if !range.is_empty() {
            // The levels are separate allocations: keep them far apart.
            let base = match level {
                Level::Documents => 0,
                Level::Superblocks => 1 << 40,
            };
            self.log
                .push((base + range.start as u64, base + range.end as u64));
        }
        slice
    }

    pub fn u32(&mut self, level: Level, at: usize) -> u32 {
        u32::from_le_bytes(self.get(level, at..at + 4).try_into().unwrap())
    }

    /// Reads `width` (at most 56) bits starting at bit `bit`, least significant first.
    pub fn bits(&mut self, level: Level, bit: usize, width: usize) -> u64 {
        assert!(width <= 56);
        if width == 0 {
            return 0;
        }
        let bytes = self.get(level, bit / 8..(bit + width).div_ceil(8));
        let mut word = [0; 8];
        word[..bytes.len()].copy_from_slice(bytes);
        (u64::from_le_bytes(word) >> (bit % 8)) & ((1 << width) - 1)
    }

    /// The cost of everything since the last call, and an empty log again.
    pub fn take(&mut self) -> Cost {
        self.log.sort_unstable();
        let (mut bytes, mut regions, mut end) = (0, 0, None);
        for &(a, b) in &self.log {
            match end {
                Some(e) if a <= e => bytes += b.saturating_sub(e),
                Some(e) => {
                    bytes += b - a;
                    regions += u64::from(a - e > GAP);
                }
                None => {
                    bytes += b - a;
                    regions += 1;
                }
            }
            end = Some(end.unwrap_or(0).max(b));
        }
        self.log.clear();
        Cost {
            bytes,
            regions,
            items: std::mem::take(&mut self.items),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlaps_gaps_and_levels() {
        let enc = Encoded {
            blocks: vec![0b1010_0101; 400],
            superblocks: vec![7; 10],
        };
        let mut p = Probe::new(&enc);
        p.get(Level::Documents, 10..20);
        p.get(Level::Documents, 0..5);
        p.get(Level::Documents, 12..15); // inside
        p.get(Level::Documents, 18..30); // overlaps
        p.get(Level::Documents, 94..95); // gap of exactly 64: same region
        p.get(Level::Documents, 160..161); // gap of 65: new region
        p.get(Level::Documents, 7..7); // nothing
        p.get(Level::Superblocks, 0..10); // other level: new region
        p.items.positions = 3;
        let c = p.take();
        assert_eq!(
            (c.bytes, c.regions, c.items.positions),
            (5 + 20 + 1 + 1 + 10, 3, 3)
        );
        assert_eq!(p.take(), Cost::default());
        assert_eq!(p.bits(Level::Documents, 6, 4), 0b0110);
        assert_eq!(p.take().bytes, 2);
    }
}
