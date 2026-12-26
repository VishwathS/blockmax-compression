//! Readers of `t56_fdir`: groups of 256 stored as pairs or packed, with fixed directory records.

use crate::access::probe::{Level, Probe};
use crate::access::timed::{Scores, Stored, Tally, Timed, add_dense, as_words, bump};
use crate::access::{Cursor, Geometry, Layout};
use crate::bs1::formats::bic_pfor32_sbd_dir::word;
use crate::bs1::formats::t56_bitmap::decode_group;
use crate::bs1::{Bs1Format, Posting, formats};
use crate::simdbp::Kernel;
use Level::{Documents, Superblocks};

const GROUP: usize = 256;

/// T56 groups with a fixed 100-byte record per 32 groups. The place of a record follows from
/// the group number, so there is no search. The cursor keeps the last decoded group.
pub struct Reader;

const T56_HEADER: usize = 16;
const RECORD: usize = 100;

fn t56_payload_start(slots: usize) -> usize {
    T56_HEADER + RECORD * slots.div_ceil(GROUP).div_ceil(32)
}

/// Payload bytes of a group with this kind byte.
fn t56_len(kind: u8) -> usize {
    match kind {
        0..=8 => 32 * usize::from(kind),
        _ => 2 * usize::from(kind - 8),
    }
}

/// Decodes a non-empty group whose payload starts at `at`, and counts it.
fn t56_group(
    p: &mut Probe,
    level: Level,
    at: usize,
    kind: u8,
    origin: u32,
    out: &mut Vec<Posting>,
) {
    let data = p.get(level, at..at + t56_len(kind));
    if kind > 8 {
        p.items.positions += u64::from(kind - 8);
        p.items.impacts += u64::from(kind - 8);
    } else {
        p.items.impacts += GROUP as u64;
    }
    decode_group(data, kind, origin, Kernel::best(16), out);
}

struct T56Cursor {
    g: Geometry,
    group: Option<u32>,
    postings: Vec<Posting>,
}

impl Cursor for T56Cursor {
    fn read(&mut self, p: &mut Probe, j: u32, out: &mut Vec<Posting>) {
        let (start, end) = self.g.span(j);
        let group = start / GROUP as u32;
        if self.group != Some(group) {
            self.group = Some(group);
            self.postings.clear();
            let record = T56_HEADER + RECORD * (group as usize / 32);
            let slot = group as usize % 32;
            let kind = p.get(Documents, record + 4 + slot..record + 5 + slot)[0];
            p.items.directory += 1;
            if kind != 0 {
                let base = p.u32(Documents, record) as usize;
                let at = record + 36 + 2 * slot;
                let offset = p.get(Documents, at..at + 2);
                let offset = usize::from(u16::from_le_bytes([offset[0], offset[1]]));
                let at = t56_payload_start(self.g.docs as usize) + 2 * (base + offset);
                let origin = group * GROUP as u32;
                t56_group(p, Documents, at, kind, origin, &mut self.postings);
            }
        }
        let inside = self.postings.iter().filter(|x| x.0 >= start && x.0 < end);
        out.extend(inside);
    }
    fn forget(&mut self) {
        self.group = None;
    }
}

impl Layout for Reader {
    fn format(&self) -> &'static dyn Bs1Format {
        &formats::t56_fdir::T56Fdir
    }
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
        let payload = t56_payload_start(g.superblocks());
        let directory = p.get(Superblocks, T56_HEADER..payload);
        let groups = g.superblocks().div_ceil(GROUP);
        p.items.directory += groups as u64;
        let mut out = Vec::new();
        for i in 0..groups {
            let record = &directory[RECORD * (i / 32)..][..RECORD];
            let (slot, kind) = (i % 32, record[4 + i % 32]);
            if kind != 0 {
                let offset = u16::from_le_bytes([record[36 + 2 * slot], record[37 + 2 * slot]]);
                let at = payload + 2 * (word(record, 0) as usize + usize::from(offset));
                t56_group(p, Superblocks, at, kind, (i * GROUP) as u32, &mut out);
            }
        }
        out
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        Box::new(T56Cursor {
            g,
            group: None,
            postings: Vec::new(),
        })
    }
}

// ---------------- the timed reader: the same steps without logging ----------------

pub struct T56State {
    kernel: Kernel,
    group: usize,
    empty: bool,
    values: [u16; GROUP],
}

/// Kind byte and payload start of group `i`; a level has `groups` groups.
#[inline(always)]
fn t56_find(b: &[u8], groups: usize, i: usize) -> (usize, usize) {
    let r = T56_HEADER + RECORD * (i / 32);
    let slot = i % 32;
    let offset = u16::from_le_bytes([b[r + 36 + 2 * slot], b[r + 37 + 2 * slot]]);
    let payload = T56_HEADER + RECORD * groups.div_ceil(32);
    (
        usize::from(b[r + 4 + slot]),
        payload + 2 * (word(b, r) as usize + usize::from(offset)),
    )
}

impl Timed for Reader {
    type State = T56State;
    const NAME: &'static str = "t56_fdir";
    fn state(_: Geometry) -> T56State {
        T56State {
            kernel: Kernel::best(16),
            group: usize::MAX,
            empty: true,
            values: [0; GROUP],
        }
    }
    fn reset(s: &mut T56State) {
        s.group = usize::MAX;
    }
    fn maxima<const C: bool>(
        t: &Stored,
        _: Geometry,
        s: &mut T56State,
        w: u16,
        ub: &mut [u16],
        n: &mut Tally,
    ) {
        let groups = ub.len().div_ceil(GROUP);
        for (i, out) in ub.chunks_mut(GROUP).enumerate() {
            let (kind, at) = t56_find(&t.sbs, groups, i);
            if kind > 8 {
                for &[p, v] in t.sbs[at..at + 2 * (kind - 8)].as_chunks::<2>().0 {
                    bump(&mut out[usize::from(p)], w, u16::from(v));
                }
                if C {
                    n.positions += kind as u64 - 8;
                    n.impacts += kind as u64 - 8;
                }
            } else if kind > 0 {
                let data = as_words(&t.sbs[at..at + 32 * kind]);
                s.kernel.unpack(16, kind, data, &mut s.values);
                add_dense(out, &s.values, w);
                if C {
                    n.impacts += GROUP as u64;
                }
            }
        }
    }
    #[inline]
    fn read<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut T56State,
        j: u32,
        w: u16,
        acc: &mut Scores,
        n: &mut Tally,
    ) {
        let start = (j * g.sb) as usize;
        let i = start / GROUP;
        if s.group != i {
            s.group = i;
            let (kind, at) = t56_find(&t.docs, (g.docs as usize).div_ceil(GROUP), i);
            s.empty = kind == 0;
            if kind > 8 {
                s.values.fill(0);
                for &[p, v] in t.docs[at..at + 2 * (kind - 8)].as_chunks::<2>().0 {
                    s.values[usize::from(p)] = u16::from(v);
                }
                if C {
                    n.positions += kind as u64 - 8;
                    n.impacts += kind as u64 - 8;
                }
            } else if kind > 0 {
                let data = as_words(&t.docs[at..at + 32 * kind]);
                s.kernel.unpack(16, kind, data, &mut s.values);
                if C {
                    n.impacts += GROUP as u64;
                }
            }
        }
        if !s.empty {
            let sb = g.sb as usize;
            add_dense(&mut acc[..sb], &s.values[start % GROUP..][..sb], w);
        }
    }
}
