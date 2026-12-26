//! Readers without logging, for timing the same reads that [`super::readers`] counts.
//!
//! Each reader follows its counting twin step by step: the same searches, the same groups
//! decoded, the same last-group cache per term. `C = true` makes it tally the numbers it
//! decodes, and `tests/access_timed.rs` compares that tally with the twin's. `C = false`
//! compiles the tally away.
//!
//! What a read produces is what search uses: superblock maxima times the term's weight are
//! added to an array of bounds, document values times the weight to the scores of the
//! superblock's documents (saturating `u16`, as in `query/live_block.rs:119-153`). So a
//! dense layout is not charged for making a list, nor a sparse one for making zeros.

use std::hint::black_box;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::Geometry;
use crate::bs1::Encoded;

/// Zero bytes after each level, so that 8-byte loads near the end stay inside. Not part of
/// the format, and never decoded.
pub const PAD: usize = 16;

/// Numbers decoded (directory items are left out).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub positions: u64,
    pub impacts: u64,
}

/// One term's stored bytes. `Arc` only so that geometries can share a document level.
pub struct Stored {
    /// Document level, then [`PAD`] zero bytes.
    pub docs: Arc<[u8]>,
    /// Superblock level, then [`PAD`] zero bytes.
    pub sbs: Arc<[u8]>,
}

impl Stored {
    pub fn new(e: &Encoded) -> Self {
        let pad = |v: &[u8]| [v, &[0; PAD]].concat().into();
        Self {
            docs: pad(&e.blocks),
            sbs: pad(&e.superblocks),
        }
    }
    /// Shares `other`'s document level if the bytes are the same.
    pub fn share(&mut self, other: &Stored) {
        if self.docs == other.docs {
            self.docs = other.docs.clone();
        }
    }
    /// Bytes of both levels, padding left out.
    pub fn len(&self) -> usize {
        self.docs.len() + self.sbs.len() - 2 * PAD
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The scores of one superblock's documents.
pub type Scores = [u16; 128];

pub trait Timed {
    /// What one term keeps between reads within a query.
    type State;
    const NAME: &'static str;
    fn state(g: Geometry) -> Self::State;
    /// Forgets the last query's term.
    fn reset(s: &mut Self::State);
    /// Adds `w` times every superblock maximum of the term to `ub`.
    fn maxima<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut Self::State,
        w: u16,
        ub: &mut [u16],
        n: &mut Tally,
    );
    /// Adds `w` times the values of superblock `j` to `acc`. Calls come in increasing `j`.
    fn read<const C: bool>(
        t: &Stored,
        g: Geometry,
        s: &mut Self::State,
        j: u32,
        w: u16,
        acc: &mut Scores,
        n: &mut Tally,
    );
}

/// Called with the type of every registered reader, because [`Timed`] has no `dyn` form.
pub trait Visitor {
    fn visit<L: Timed>(&mut self, name: &'static str);
}

/// Replays one query: every superblock maximum of each term, then each selected superblock
/// for every term, in the order of Parker's loop (superblocks ascending, terms inside).
/// `ub` must be zero. Returns the times of the two parts.
pub fn replay<L: Timed, const C: bool>(
    g: Geometry,
    terms: &[(&Stored, u16)],
    selected: &[u32],
    states: &mut [L::State],
    ub: &mut [u16],
    n: &mut Tally,
    mut sink: impl FnMut(&Scores),
) -> (Duration, Duration) {
    let states = &mut states[..terms.len()];
    let t0 = Instant::now();
    for (&(t, w), s) in terms.iter().zip(states.iter_mut()) {
        L::reset(s);
        L::maxima::<C>(t, g, s, w, ub, n);
    }
    black_box(&mut *ub);
    let t1 = Instant::now();
    for &j in selected {
        let mut acc = [0; 128];
        for (&(t, w), s) in terms.iter().zip(states.iter_mut()) {
            L::read::<C>(t, g, s, j, w, &mut acc, n);
        }
        sink(black_box(&acc));
    }
    (t1 - t0, t1.elapsed())
}

// ---------------------------------------------------------------- shared helpers

/// 8 little-endian bytes from `at`. `at` lies in the level, so [`PAD`] covers the rest.
#[inline(always)]
pub fn load(b: &[u8], at: usize) -> u64 {
    debug_assert!(at + 8 <= b.len());
    // SAFETY: every caller's `at` comes from the format's own offsets and is at most the
    // level's length; `Stored` appends 16 bytes. Checked in debug builds.
    u64::from_le(unsafe { b.as_ptr().add(at).cast::<u64>().read_unaligned() })
}

/// `width` (at most 56) bits from bit `bit`.
#[inline(always)]
pub fn bits(b: &[u8], bit: usize, width: usize) -> u64 {
    (load(b, bit / 8) >> (bit % 8)) & ((1 << width) - 1)
}

#[inline(always)]
pub fn bump(slot: &mut u16, w: u16, v: u16) {
    *slot = slot.saturating_add(v.wrapping_mul(w));
}

#[inline(always)]
pub fn add_dense(out: &mut [u16], values: &[u16], w: u16) {
    for (o, &v) in out.iter_mut().zip(values) {
        bump(o, w, v);
    }
}

/// Little-endian words in place; the stored offsets are even and `Arc<[u8]>` starts aligned.
#[inline(always)]
pub fn as_words(b: &[u8]) -> &[u16] {
    // SAFETY: every bit pattern is a valid u16.
    let (head, words, _) = unsafe { b.align_to::<u16>() };
    assert!(head.is_empty() && cfg!(target_endian = "little"));
    words
}

#[inline(always)]
pub fn varint(b: &[u8], at: &mut usize) -> u32 {
    let (mut x, mut shift) = (0, 0);
    loop {
        let c = b[*at];
        *at += 1;
        x |= u32::from(c & 127) << shift;
        if c < 128 {
            return x;
        }
        shift += 7;
    }
}

/// Offset of set bit number `k` (from 0) of `x`.
#[inline(always)]
pub fn select_bit(mut x: u64, k: usize) -> usize {
    #[cfg(all(target_arch = "x86_64", target_feature = "bmi2"))]
    {
        // SAFETY: compiled only when the build targets BMI2.
        x = unsafe { std::arch::x86_64::_pdep_u64(1 << k, x) };
    }
    #[cfg(not(all(target_arch = "x86_64", target_feature = "bmi2")))]
    for _ in 0..k {
        x &= x - 1;
    }
    x.trailing_zeros() as usize
}
