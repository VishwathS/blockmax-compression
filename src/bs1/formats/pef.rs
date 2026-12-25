//! Reference format `pef`: Partitioned Elias-Fano positions plus one byte per value, at both
//! levels (the lab's `PartitionedEf`, serialized by `PartitionedEf::to_bytes`). This is the
//! BS1_1 "PEF" layout measured on real bytes.

use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};
use crate::lab::pef::PartitionedEf;

pub struct PefBoth;

fn write(n: usize, list: &[Posting]) -> Vec<u8> {
    let (pos, vals): (Vec<u32>, Vec<u8>) = list.iter().copied().unzip();
    let row = PartitionedEf::encode_postings(n, &pos, vals);
    let mut out = Vec::new();
    PartitionedEf::to_bytes(&row, &mut out);
    out
}

pub(crate) fn read(n: usize, bytes: &[u8]) -> Vec<Posting> {
    let (row, _) = PartitionedEf::from_bytes(n, bytes);
    let mut out = Vec::new();
    PartitionedEf::visit_postings(&row, |p, v| out.push((p, v)));
    out
}

impl Bs1Format for PefBoth {
    fn name(&self) -> &'static str {
        "pef"
    }
    fn describe(&self) -> &'static str {
        "Both levels as Partitioned Elias-Fano positions plus one byte per value."
    }
    fn encode(&self, docs: u32, sb: u32, postings: &[Posting]) -> Encoded {
        let slots = docs.div_ceil(sb) as usize;
        Encoded {
            blocks: write(docs as usize, postings),
            superblocks: write(slots, &superblock_maxima(postings, sb)),
        }
    }
    fn decode_blocks(&self, docs: u32, _sb: u32, enc: &Encoded) -> Vec<Posting> {
        read(docs as usize, &enc.blocks)
    }
    fn decode_superblocks(&self, docs: u32, sb: u32, enc: &Encoded) -> Vec<Posting> {
        read(docs.div_ceil(sb) as usize, &enc.superblocks)
    }
}
