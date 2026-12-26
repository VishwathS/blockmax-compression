//! Access simulator: counts what a block-size-one layout must read and decode to serve the
//! reads of real queries. Counts, not times. Only the query terms that beta keeps are
//! counted. Design: `research/simulator_plan.md`; program: `examples/bs1_access.rs`.
//!
//! Search makes two kinds of read per kept term: every superblock maximum of the term, and
//! the document values of each selected superblock.

/// Declares the reader files and lists them. One name per format: the file
/// `readers/<name>.rs`, which must define `Reader` with both [`Layout`] and [`timed::Timed`].
macro_rules! register {
    ($($name:ident),* $(,)?) => {
        $(pub mod $name;)*

        /// The counting readers, in the order of the output tables.
        pub const ALL: &[&dyn super::Layout] = &[$(&$name::Reader {}),*];

        /// Shows every timed reader to `v`, in the same order.
        pub fn each_timed(v: &mut impl super::timed::Visitor) {
            $(v.visit::<$name::Reader>(stringify!($name));)*
        }
    };
}

pub mod answers;
pub mod ciff;
pub mod probe;
pub mod readers;
pub mod select;
pub mod timed;

use std::collections::HashMap;

use crate::bs1::{Bs1Format, Encoded, Posting, superblock_maxima};
use probe::{Cost, Probe};

/// Collection size and superblock size.
#[derive(Clone, Copy, Debug)]
pub struct Geometry {
    pub docs: u32,
    pub sb: u32,
}

impl Geometry {
    pub fn superblocks(self) -> usize {
        self.docs.div_ceil(self.sb) as usize
    }
    /// Documents of superblock `j`.
    pub fn span(self, j: u32) -> (u32, u32) {
        (
            j * self.sb,
            (j * self.sb).saturating_add(self.sb).min(self.docs),
        )
    }
}

/// How a layout serves the all-maxima read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaximaRead {
    /// From the superblock level alone.
    SuperblockLevel,
    /// The layout cannot do this read: it decodes every document position of the term.
    FullDecode,
}

impl MaximaRead {
    pub fn text(self) -> &'static str {
        match self {
            MaximaRead::SuperblockLevel => "superblock level only",
            MaximaRead::FullDecode => "full decode from the term's start",
        }
    }
}

/// A layout with counting readers over the bytes its [`Bs1Format`] stores.
pub trait Layout: Sync {
    fn format(&self) -> &'static dyn Bs1Format;
    fn maxima_read(&self) -> MaximaRead {
        MaximaRead::SuperblockLevel
    }
    /// All `(superblock, maximum)` pairs with a nonzero maximum.
    fn read_maxima(&self, g: Geometry, p: &mut Probe) -> Vec<Posting>;
    /// A reader for one term within one query.
    fn cursor(&self, g: Geometry) -> Box<dyn Cursor>;
}

/// Reads single superblocks of one term, in increasing order, keeping what it last decoded.
pub trait Cursor {
    /// Appends the postings of superblock `j` (nothing if the term has none there).
    fn read(&mut self, p: &mut Probe, j: u32, out: &mut Vec<Posting>);
    /// Makes the next read cost as much as the first one.
    fn forget(&mut self);
}

/// One encoded term with its reference answers.
pub struct Term<'a> {
    g: Geometry,
    layout: &'a dyn Layout,
    enc: Encoded,
    postings: &'a [Posting],
    index: &'a Occupied,
    cold: HashMap<u32, Cost>,
}

/// Where each superblock's postings are: superblock `j` owns `starts[j]..starts[j + 1]`.
pub struct Occupied {
    starts: Vec<u32>,
}

impl Occupied {
    pub fn new(g: Geometry, postings: &[Posting]) -> Self {
        let n = g.docs.div_ceil(g.sb) as usize;
        let mut starts = vec![0u32; n + 1];
        for p in postings {
            starts[(p.0 / g.sb) as usize + 1] += 1;
        }
        for j in 0..n {
            starts[j + 1] += starts[j];
        }
        Self { starts }
    }
    fn range(&self, j: u32) -> std::ops::Range<usize> {
        self.starts[j as usize] as usize..self.starts[j as usize + 1] as usize
    }
    pub fn has(&self, j: u32) -> bool {
        !self.range(j).is_empty()
    }
}

/// Costs of one term's one-superblock reads in one query.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QueryCost {
    /// Occupied pairs; the last decoded group is kept between reads.
    pub cursor: Cost,
    /// Occupied pairs; nothing is kept between reads.
    pub cold: Cost,
    /// Occupied and empty pairs, with the cursor: what Parker's loop reads.
    pub with_empty: Cost,
    pub occupied: u64,
    pub empty: u64,
    /// Postings in the occupied pairs: the values the query needs.
    pub useful: u64,
}

impl<'a> Term<'a> {
    pub fn new(
        g: Geometry,
        layout: &'a dyn Layout,
        postings: &'a [Posting],
        index: &'a Occupied,
    ) -> Self {
        Self {
            g,
            layout,
            enc: layout.format().encode(g.docs, g.sb, postings),
            postings,
            index,
            cold: HashMap::new(),
        }
    }

    pub fn encoded(&self) -> &Encoded {
        &self.enc
    }

    /// Test aid: replaces the reference answers, so that a right reader looks wrong.
    #[doc(hidden)]
    pub fn corrupt_reference(&mut self, postings: &'a [Posting]) {
        self.postings = postings;
    }

    /// Cost of the all-maxima read. Panics if the reader's answer is wrong.
    pub fn maxima(&self) -> Cost {
        let mut p = Probe::new(&self.enc);
        let got = self.layout.read_maxima(self.g, &mut p);
        assert!(
            got == superblock_maxima(self.postings, self.g.sb),
            "{}: wrong superblock maxima",
            self.layout.format().name()
        );
        p.take()
    }

    fn checked(&self, c: &mut dyn Cursor, p: &mut Probe, j: u32, out: &mut Vec<Posting>) {
        out.clear();
        c.read(p, j, out);
        assert!(
            out[..] == self.postings[self.index.range(j)],
            "{}: wrong postings for superblock {j}",
            self.layout.format().name()
        );
    }

    /// Replays the reads of one query. Panics if any answer is wrong.
    pub fn query(&mut self, selected: &[u32]) -> QueryCost {
        let mut r = QueryCost::default();
        let mut out = Vec::new();
        let mut cold = std::mem::take(&mut self.cold);
        let mut p = Probe::new(&self.enc);

        let mut all = self.layout.cursor(self.g);
        for &j in selected {
            self.checked(&mut *all, &mut p, j, &mut out);
        }
        r.with_empty = p.take();

        let mut kept = self.layout.cursor(self.g);
        for &j in selected.iter().filter(|&&j| self.index.has(j)) {
            self.checked(&mut *kept, &mut p, j, &mut out);
            r.occupied += 1;
            r.useful += out.len() as u64;
        }
        r.cursor = p.take();
        r.empty = selected.len() as u64 - r.occupied;

        // A cold read costs the same in every query, so each superblock is read once.
        for &j in selected.iter().filter(|&&j| self.index.has(j)) {
            let cost = cold.entry(j).or_insert_with(|| {
                all.forget();
                self.checked(&mut *all, &mut p, j, &mut out);
                p.take()
            });
            r.cold.add(cost);
        }
        self.cold = cold;
        r
    }
}
