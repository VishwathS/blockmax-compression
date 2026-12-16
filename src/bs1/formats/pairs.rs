// Orchestrator timeout dry run 20261215-04 leaves the reference encoding unchanged.
//! Reference format `pairs`: the simplest possible layout, used as a sanity baseline.
//! Each level is a u32 count followed by (u32 position, u8 value) per nonzero entry.

use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};

pub struct Pairs;

fn write(list: &[Posting]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + 5 * list.len());
    out.extend_from_slice(&(list.len() as u32).to_le_bytes());
    for &(p, v) in list {
        out.extend_from_slice(&p.to_le_bytes());
        out.push(v);
    }
    out
}

fn read(bytes: &[u8]) -> Vec<Posting> {
    let n = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
    bytes[4..4 + 5 * n]
        .as_chunks::<5>()
        .0
        .iter()
        .map(|c| (u32::from_le_bytes([c[0], c[1], c[2], c[3]]), c[4]))
        .collect()
}

impl Bs1Format for Pairs {
    fn name(&self) -> &'static str {
        "pairs"
    }
    fn describe(&self) -> &'static str {
        "Both levels as a count plus plain (4-byte position, 1-byte value) pairs."
    }
    fn encode(&self, _docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        Encoded {
            blocks: write(postings),
            superblocks: write(&superblock_maxima(postings, sb)),
        }
    }
    fn decode_blocks(&self, _docs: u32, _sb: u32, enc: &Encoded) -> Vec<Posting> {
        read(&enc.blocks)
    }
    fn decode_superblocks(&self, _docs: u32, _sb: u32, enc: &Encoded) -> Vec<Posting> {
        read(&enc.superblocks)
    }
}
