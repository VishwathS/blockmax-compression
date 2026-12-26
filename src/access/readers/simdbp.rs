//! Readers of `simdbp`: dense SIMDBP, the baseline of every timing row (frozen).

use crate::SimdBp256;
use crate::access::probe::{Level, Probe};
use crate::access::timed::{Scores, Stored, Tally, Timed, add_dense, as_words};
use crate::access::{Cursor, Geometry, Layout};
use crate::bs1::{Bs1Format, Posting, formats};
use crate::simdbp::Kernel;
use Level::{Documents, Superblocks};

const GROUP: usize = 256;

/// Dense SIMDBP, read as Parker's `Decompressor` does
/// (`hierarchical_pruning/src/index/compress_simdbp.rs`): `init` unpacks the 4-bit width of
/// every group of the row and sums them into offsets, because no offset is stored. Then
/// `decompress_block` unpacks a whole group and keeps it. An empty group still produces 256
/// zeros but reads no payload.
pub struct Reader;

struct SimdbpRow {
    level: Level,
    n: usize,
    /// Width and payload start of every group; empty until the first read.
    groups: Vec<(u8, u32)>,
    charged: bool,
    group: Option<usize>,
    values: [u16; GROUP],
}

impl SimdbpRow {
    fn new(level: Level, n: usize) -> Self {
        Self {
            level,
            n,
            groups: Vec::new(),
            charged: false,
            group: None,
            values: [0; GROUP],
        }
    }
    fn load(&mut self, p: &mut Probe, g: usize) {
        if !self.charged {
            // `forget` keeps the parsed widths but pays for reading them again.
            let bytes = p.get(self.level, 0..SimdBp256::headers_len(self.n));
            p.items.directory += self.n.div_ceil(GROUP) as u64;
            self.charged = true;
            if self.groups.is_empty() {
                let kernel = Kernel::best(16);
                let mut at = bytes.len();
                for header in bytes.chunks(SimdBp256::HEADER_BYTES) {
                    let mut widths = [0u16; GROUP];
                    kernel.unpack(16, 4, &words(header), &mut widths);
                    for w in widths {
                        self.groups.push((w as u8, at as u32));
                        at += SimdBp256::group_data_bytes(usize::from(w));
                    }
                }
            }
        }
        if self.group == Some(g) {
            return;
        }
        self.group = Some(g);
        p.items.impacts += GROUP.min(self.n - g * GROUP) as u64;
        let (w, at) = self.groups[g];
        self.values.fill(0);
        if w > 0 {
            let at = at as usize;
            let end = at + SimdBp256::group_data_bytes(usize::from(w));
            let data = p.get(self.level, at..end);
            Kernel::best(16).unpack(16, usize::from(w), &words(data), &mut self.values);
        }
    }
}

fn words(bytes: &[u8]) -> Vec<u16> {
    let pairs = bytes.as_chunks::<2>().0;
    pairs.iter().map(|&b| u16::from_le_bytes(b)).collect()
}

impl Layout for Reader {
    fn format(&self) -> &'static dyn Bs1Format {
        &formats::simdbp::Simdbp
    }
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting> {
        let n = g.superblocks();
        let mut row = SimdbpRow::new(Superblocks, n);
        let mut out = Vec::new();
        for i in 0..n.div_ceil(GROUP) {
            row.load(p, i);
            for (k, &v) in row.values.iter().enumerate().filter(|x| *x.1 != 0) {
                out.push(((i * GROUP + k) as u32, v as u8));
            }
        }
        out
    }
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor> {
        Box::new((g, SimdbpRow::new(Documents, g.docs as usize)))
    }
}

impl Cursor for (Geometry, SimdbpRow) {
    fn read(&mut self, p: &mut Probe, j: u32, out: &mut Vec<Posting>) {
        // A superblock has at most 128 documents, so it lies in one group.
        let (start, end) = self.0.span(j);
        self.1.load(p, start as usize / GROUP);
        for d in start..end {
            let v = self.1.values[d as usize % GROUP];
            if v != 0 {
                out.push((d, v as u8));
            }
        }
    }
    fn forget(&mut self) {
        self.1.charged = false;
        self.1.group = None;
    }
}

// ---------------- the timed reader: the same steps without logging ----------------

struct Row {
    n: usize,
    kernel: Kernel,
    widths: Vec<u16>,
    offsets: Vec<u32>,
    ready: bool,
    group: usize,
    values: [u16; GROUP],
}

impl Row {
    fn new(n: usize) -> Self {
        let groups = n.div_ceil(GROUP);
        Self {
            n,
            kernel: Kernel::best(16),
            widths: vec![0; groups.next_multiple_of(GROUP)],
            offsets: vec![0; groups],
            ready: false,
            group: usize::MAX,
            values: [0; GROUP],
        }
    }
    fn reset(&mut self) {
        self.ready = false;
        self.group = usize::MAX;
    }
    #[inline]
    fn load<const C: bool>(&mut self, bytes: &[u8], g: usize, n: &mut Tally) {
        if !self.ready {
            self.ready = true;
            let start = SimdBp256::headers_len(self.n);
            let headers = as_words(&bytes[..start])
                .as_chunks::<{ SimdBp256::HEADER_BYTES / 2 }>()
                .0;
            for (h, w) in headers.iter().zip(self.widths.as_chunks_mut::<GROUP>().0) {
                self.kernel.unpack(16, 4, h, w);
            }
            let mut at = start;
            for (o, &w) in self.offsets.iter_mut().zip(&self.widths) {
                *o = at as u32;
                at += SimdBp256::group_data_bytes(usize::from(w));
            }
        }
        if self.group == g {
            return;
        }
        self.group = g;
        if C {
            n.impacts += GROUP.min(self.n - g * GROUP) as u64;
        }
        let w = usize::from(self.widths[g]);
        if w == 0 {
            self.values.fill(0);
        } else {
            let at = self.offsets[g] as usize;
            let data = &bytes[at..at + SimdBp256::group_data_bytes(w)];
            self.kernel.unpack(16, w, as_words(data), &mut self.values);
        }
    }
}

pub struct SimdbpState {
    docs: Row,
    sbs: Row,
}

impl Timed for Reader {
    type State = SimdbpState;
    const NAME: &'static str = "simdbp";
    fn state(g: Geometry) -> SimdbpState {
        SimdbpState {
            docs: Row::new(g.docs as usize),
            sbs: Row::new(g.superblocks()),
        }
    }
    fn reset(s: &mut SimdbpState) {
        s.docs.reset();
        s.sbs.reset();
    }
    fn maxima<const C: bool>(
        t: &Stored,
        _: Geometry,
        s: &mut SimdbpState,
        w: u16,
        ub: &mut [u16],
        n: &mut Tally,
    ) {
        for (i, out) in ub.chunks_mut(GROUP).enumerate() {
            s.sbs.load::<C>(&t.sbs, i, n);
            add_dense(out, &s.sbs.values, w);
        }
    }
    #[inline]
    fn read<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut SimdbpState,
        j: u32,
        w: u16,
        acc: &mut Scores,
        n: &mut Tally,
    ) {
        let start = (j * g.sb) as usize;
        s.docs.load::<C>(&t.docs, start / GROUP, n);
        let sb = g.sb as usize;
        add_dense(&mut acc[..sb], &s.docs.values[start % GROUP..][..sb], w);
    }
}
