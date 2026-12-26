//! The codec lab: a fast offline loop for trying block-max codec ideas.
//!
//! The rest of the crate measures codecs by **whole-row** decode speed. Search doesn't
//! do that: for every superblock that survives the superblock filter, it reads the
//! 16 block maxes under it (bsize 128 / 8 = 16) for each query term. So the lab
//! measures a codec by how fast it decodes one **window** of [`WINDOW`] consecutive,
//! 16-aligned values (window `w` = values `16w .. 16w + 16`), plus its size.
//!
//! Lab codecs implement [`LabCodec`], a trait separate from
//! [`BlockCodec`](crate::BlockCodec) on purpose:
//! - `encode` returns a ready-to-read row (`Self::Row`) that may hold an in-memory index
//!   built at load time (like Parker's `Decompressor::init`), next to the bytes an index
//!   file would store. [`LabCodec::stored_bytes`] counts only the stored bytes.
//! - Rows are `u8` block maxes (what the grids hold); decoded values are `u16`, as in
//!   Parker's search.
//!
//! Experimental codecs live here and nowhere else, so trying an idea doesn't touch the
//! registry or the byte-exact SIMDBP port. See `examples/codec_lab.rs` for the bench.

pub mod basic;
pub mod ef;
pub mod g8iu;
pub mod hybrid;
pub mod optpfd;
pub mod packed_pairs;
pub mod pef;
pub mod pfor;
pub mod posting;
pub mod query_traffic;
pub mod replay;
pub mod simple;
pub mod window;

/// Values per window: the block maxes under one superblock (128-doc superblocks over
/// 8-doc blocks).
pub const WINDOW: usize = 16;

/// Where a row's stored bytes go. `meta + dense + sparse == stored_bytes`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    /// Headers, offsets, masks: anything that isn't a value payload.
    pub meta: usize,
    /// Bit-packed payload.
    pub dense: usize,
    /// Position/value pairs (or exceptions).
    pub sparse: usize,
}

impl Parts {
    pub fn total(&self) -> usize {
        self.meta + self.dense + self.sparse
    }
}

/// A codec on the lab bench. Codecs are small config values (e.g. a threshold), and
/// the bench is generic over them, so each codec's hot loop is compiled separately
/// (no dynamic dispatch inside the timed code).
pub trait LabCodec {
    /// An encoded row, ready to read: stored bytes plus any in-memory index.
    type Row;

    /// Name used in the CSV. Must be unique among the codecs on the bench.
    fn name(&self) -> String;

    /// Encodes one row of block maxes.
    fn encode(&self, values: &[u8]) -> Self::Row;

    /// Number of values in the row.
    fn len(&self, row: &Self::Row) -> usize;

    /// Bytes an index file would store for this row (in-memory helpers excluded).
    fn stored_bytes(&self, row: &Self::Row) -> usize {
        self.parts(row).total()
    }

    /// The stored bytes split by kind.
    fn parts(&self, row: &Self::Row) -> Parts;

    /// Decodes window `window` (values `16 × window ..`) into `out`. Positions past
    /// the end of the row (a partial last window) are set to 0.
    ///
    /// # Panics
    ///
    /// May panic if `window >= num_windows(len)`.
    fn decode_window(&self, row: &Self::Row, window: usize, out: &mut [u16; WINDOW]);

    /// Decodes the whole row. `out.len()` must equal `len(row)`.
    fn decode_all(&self, row: &Self::Row, out: &mut [u16]);

    /// K (replay): decodes the 256-value group `g` (values `256 g .. 256 g + 256`; positions
    /// past the end of the row are 0) — what a stateful search cursor does on its first
    /// read of a group before serving the group's other windows from the buffer.
    /// Default: the group's 16 windows one by one. Codecs override it with their natural
    /// whole-group decode.
    fn decode_group(&self, row: &Self::Row, g: usize, out: &mut [u16; GROUP]) {
        let nw = num_windows(self.len(row));
        for s in 0..GROUP / WINDOW {
            let w = g * (GROUP / WINDOW) + s;
            let dst: &mut [u16; WINDOW] =
                (&mut out[s * WINDOW..(s + 1) * WINDOW]).try_into().unwrap();
            if w < nw {
                self.decode_window(row, w, dst);
            } else {
                dst.fill(0);
            }
        }
    }

    /// K (replay): group `g` will be read soon (software prefetch of its data). Default:
    /// nothing; see [`LabCodec::HAS_PREFETCH`].
    #[inline]
    fn prefetch_group(&self, _row: &Self::Row, _g: usize) {}

    /// True if [`LabCodec::prefetch_group`] does something for this codec.
    const HAS_PREFETCH: bool = false;
}

/// K (replay): values per group read by [`LabCodec::decode_group`] (one AVX2 SIMDBP group).
pub const GROUP: usize = 256;

/// Prefetches the cache line holding `p` (no-op off x86_64).
#[inline(always)]
pub fn prefetch_ptr<T>(p: *const T) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: prefetch never faults, whatever the address.
    unsafe {
        std::arch::x86_64::_mm_prefetch(p as *const i8, std::arch::x86_64::_MM_HINT_T0);
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = p;
}

/// Something that runs once per codec, generically (so the codec's code is inlined
/// into it). Rust closures can't be generic, so the bench passes one of these instead.
pub trait CodecVisitor {
    fn visit<C: LabCodec>(&mut self, codec: &C);
}

/// Every codec on the bench, as a plain value that can sit in a list or come from the
/// command line. [`LabEntry::accept`] turns it into the concrete codec type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabEntry {
    Raw,
    SimdBp128,
    SimdBp256,
    /// Our reconstruction of Parker's hybrid (no sparse limit).
    ParkerHybridRepro,
    /// The hybrid with sparse groups limited to at most T pairs (T = 0: never sparse).
    HybridT(usize),
    HybridMask,
    HybridBranchless,
    HybridMaskBranchless,
    PFor256,
    /// Elias-Fano positions (crate `sucds`) + 1-byte values.
    EliasFanoPosVal,
    /// H2: SimdBp256 with the single-window extract.
    SimdBp256Window,
    /// H2: the hybrid with the single-window extract for dense groups.
    HybridWindow,
    /// H2: Hybrid+Mask with the single-window extract.
    HybridMaskWindow,
    /// H5: Hybrid+Window with compact metadata.
    HybridWindowMeta,
    /// H5: Hybrid+Mask+Window with compact metadata.
    HybridMaskWindowMeta,
    /// I2: Hybrid+Mask+Window+Meta with a per-window pair index in sparse groups of more
    /// than T pairs (T must be one of [`IDX_T`]).
    HybridIdx(usize),
    /// M3: the T hybrid with packed (gap + value bit-packed) sparse groups, at most T pairs.
    HybridPackedT(usize),
    /// H3: Partitioned Elias-Fano positions + byte values.
    PartitionedEf,
    /// H3: OptPFD on gaps and values, 128-posting chunks.
    OptPfd,
    /// H3: Simple16 on gaps and values, 128-posting chunks.
    Simple16,
    /// H3: Simple8b on gaps and values, 128-posting chunks.
    Simple8b,
    /// H3: VarintG8IU on interleaved gaps and values, 128-posting chunks.
    VarintG8iu,
}

/// Thresholds for the sparse-threshold sweep (idea c). T >= 128 equals no limit,
/// because a sparse group always has fewer than 128 pairs.
pub const SWEEP_T: [usize; 8] = [0, 1, 2, 4, 8, 16, 32, 64];

/// I2: pair-count thresholds above which a sparse group gets a window index.
pub const IDX_T: [usize; 5] = [0, 4, 8, 16, 32];

impl LabEntry {
    /// The F2 starting set.
    pub fn f2() -> Vec<LabEntry> {
        vec![
            LabEntry::Raw,
            LabEntry::SimdBp128,
            LabEntry::SimdBp256,
            LabEntry::ParkerHybridRepro,
        ]
    }

    /// H2: single-window extract variants.
    pub fn h2() -> Vec<LabEntry> {
        vec![
            LabEntry::SimdBp256Window,
            LabEntry::HybridWindow,
            LabEntry::HybridMaskWindow,
        ]
    }

    /// H5: compact hybrid metadata.
    pub fn h5() -> Vec<LabEntry> {
        vec![LabEntry::HybridWindowMeta, LabEntry::HybridMaskWindowMeta]
    }

    /// I2: window-index variants.
    pub fn i2() -> Vec<LabEntry> {
        IDX_T.iter().map(|&t| LabEntry::HybridIdx(t)).collect()
    }

    /// H3: Parker's codec list on the posting-list view of a row.
    pub fn h3() -> Vec<LabEntry> {
        vec![
            LabEntry::PartitionedEf,
            LabEntry::OptPfd,
            LabEntry::Simple16,
            LabEntry::Simple8b,
            LabEntry::VarintG8iu,
        ]
    }

    /// Every codec (F2 set + F3 ideas a-d + H2/H3).
    pub fn all() -> Vec<LabEntry> {
        let mut v = LabEntry::f2();
        v.extend([
            LabEntry::HybridMask,
            LabEntry::HybridBranchless,
            LabEntry::HybridMaskBranchless,
            LabEntry::PFor256,
            LabEntry::EliasFanoPosVal,
        ]);
        v.extend(LabEntry::h2());
        v.extend(LabEntry::h3());
        v.extend(LabEntry::h5());
        v.extend(LabEntry::i2());
        v.extend(SWEEP_T.iter().map(|&t| LabEntry::HybridT(t)));
        v.extend([16, 24, 32, 48].map(LabEntry::HybridPackedT));
        v
    }

    /// Calls `v.visit(&codec)` with this entry's concrete codec.
    pub fn accept<V: CodecVisitor>(self, v: &mut V) {
        match self {
            LabEntry::Raw => v.visit(&basic::LabRaw),
            LabEntry::SimdBp128 => v.visit(&basic::LabSimdBp128::default()),
            LabEntry::SimdBp256 => v.visit(&basic::LabSimdBp256::default()),
            LabEntry::ParkerHybridRepro => v.visit(&hybrid::ParkerHybridRepro::unlimited()),
            LabEntry::HybridT(t) => v.visit(&hybrid::ParkerHybridRepro::with_sparse_max(t)),
            LabEntry::HybridMask => v.visit(&hybrid::HybridMask::unlimited()),
            LabEntry::HybridBranchless => v.visit(&hybrid::HybridBranchless::unlimited()),
            LabEntry::HybridMaskBranchless => v.visit(&hybrid::HybridMaskBranchless::unlimited()),
            LabEntry::PFor256 => v.visit(&pfor::PFor256),
            LabEntry::EliasFanoPosVal => v.visit(&ef::EliasFanoPosVal),
            LabEntry::SimdBp256Window => v.visit(&basic::LabSimdBp256Window),
            LabEntry::HybridWindow => v.visit(&hybrid::HybridWindow::unlimited()),
            LabEntry::HybridMaskWindow => v.visit(&hybrid::HybridMaskWindow::unlimited()),
            LabEntry::HybridWindowMeta => v.visit(&hybrid::HybridCompact::<false>),
            LabEntry::HybridMaskWindowMeta => v.visit(&hybrid::HybridCompact::<true>),
            LabEntry::HybridIdx(0) => v.visit(&hybrid::HybridCompact::<true, 0>),
            LabEntry::HybridIdx(4) => v.visit(&hybrid::HybridCompact::<true, 4>),
            LabEntry::HybridIdx(8) => v.visit(&hybrid::HybridCompact::<true, 8>),
            LabEntry::HybridIdx(16) => v.visit(&hybrid::HybridCompact::<true, 16>),
            LabEntry::HybridIdx(32) => v.visit(&hybrid::HybridCompact::<true, 32>),
            LabEntry::HybridIdx(t) => panic!("HybridIdx({t}): T must be one of {IDX_T:?}"),
            LabEntry::HybridPackedT(t) => v.visit(&packed_pairs::HybridPacked { sparse_max: t }),
            LabEntry::PartitionedEf => v.visit(&pef::PartitionedEf),
            LabEntry::OptPfd => v.visit(&posting::Chunked(optpfd::OptPfdChunk)),
            LabEntry::Simple16 => v.visit(&posting::Chunked(simple::SimpleChunk(
                simple::SimpleKind::S16,
            ))),
            LabEntry::Simple8b => v.visit(&posting::Chunked(simple::SimpleChunk(
                simple::SimpleKind::S8b,
            ))),
            LabEntry::VarintG8iu => v.visit(&posting::Chunked(g8iu::G8iuChunk::default())),
        }
    }

    /// The codec's CSV name.
    pub fn name(self) -> String {
        struct NameOf(String);
        impl CodecVisitor for NameOf {
            fn visit<C: LabCodec>(&mut self, codec: &C) {
                self.0 = codec.name();
            }
        }
        let mut n = NameOf(String::new());
        self.accept(&mut n);
        n.0
    }

    /// Looks a codec up by name (case-insensitive) among [`LabEntry::all`].
    pub fn from_name(name: &str) -> Option<LabEntry> {
        LabEntry::all()
            .into_iter()
            .find(|e| e.name().eq_ignore_ascii_case(name))
    }
}

/// Number of windows in a row of `n` values (the last one may be partial).
pub fn num_windows(n: usize) -> usize {
    n.div_ceil(WINDOW)
}

/// Bit width of a value: 0 for 0, else position of the highest set bit + 1.
pub fn bit_width(v: u16) -> usize {
    (u16::BITS - v.leading_zeros()) as usize
}

// ---------------------------------------------------------------------------------
// List-length bins
// ---------------------------------------------------------------------------------

/// Power-of-two bin of a term's list length (number of nonzero block maxes).
/// Bin 0 = no nonzero at all; bin `b >= 1` = lengths in `[2^(b-1), 2^b)`.
pub fn bin_of(nonzeros: u64) -> usize {
    if nonzeros == 0 {
        0
    } else {
        // ilog2(1) = 0 → bin 1 = [1, 2); ilog2(2..=3) = 1 → bin 2 = [2, 4); ...
        nonzeros.ilog2() as usize + 1
    }
}

/// Inclusive edges `(lo, hi)` of bin `b`: bin 0 = (0, 0), bin b = (2^(b-1), 2^b - 1).
pub fn bin_edges(b: usize) -> (u64, u64) {
    if b == 0 {
        (0, 0)
    } else {
        (1u64 << (b - 1), (1u64 << b) - 1)
    }
}

// ---------------------------------------------------------------------------------
// Small deterministic RNG (no extra dependency; reproducible from a seed)
// ---------------------------------------------------------------------------------

/// SplitMix64: tiny, fast, good enough for picking samples. Same seed → same samples.
#[derive(Clone, Debug)]
pub struct SplitMix64(u64);

impl SplitMix64 {
    pub fn new(seed: u64) -> Self {
        SplitMix64(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `[0, n)`. `n` must be > 0. (Multiply-shift; the bias is < n / 2^64.)
    pub fn below(&mut self, n: usize) -> usize {
        assert!(n > 0, "below(0)");
        ((self.next_u64() as u128 * n as u128) >> 64) as usize
    }

    /// Uniform in `(0, 1]`.
    pub fn unit_open0(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64 + 1.0) / (1u64 << 53) as f64
    }
}

/// Picks up to `k` distinct indices from `weights` (all > 0), with probability
/// proportional to weight (Efraimidis–Spirakis: key = u^(1/w), keep the k largest).
/// Returned in increasing index order.
pub fn weighted_sample_without_replacement(
    weights: &[f64],
    k: usize,
    rng: &mut SplitMix64,
) -> Vec<usize> {
    let mut keyed: Vec<(f64, usize)> = weights
        .iter()
        .enumerate()
        .map(|(i, &w)| {
            assert!(w > 0.0, "weights must be > 0");
            // ln(key) = ln(u) / w: same order as u^(1/w), without underflow.
            (rng.unit_open0().ln() / w, i)
        })
        .collect();
    // Largest keys first.
    keyed.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut picked: Vec<usize> = keyed.into_iter().take(k).map(|(_, i)| i).collect();
    picked.sort_unstable();
    picked
}

/// Draws index `i` with probability `weights[i] / sum` (with replacement), using a
/// prefix-sum table built once.
pub struct WeightedPicker {
    cumulative: Vec<f64>,
}

impl WeightedPicker {
    pub fn new(weights: &[f64]) -> Self {
        assert!(
            !weights.is_empty(),
            "WeightedPicker needs at least one weight"
        );
        let mut total = 0.0;
        let cumulative = weights
            .iter()
            .map(|&w| {
                assert!(w > 0.0, "weights must be > 0");
                total += w;
                total
            })
            .collect();
        WeightedPicker { cumulative }
    }

    pub fn pick(&self, rng: &mut SplitMix64) -> usize {
        let total = *self.cumulative.last().unwrap();
        let x = rng.unit_open0() * total; // in (0, total]
        // First index whose cumulative weight reaches x.
        self.cumulative
            .partition_point(|&c| c < x)
            .min(self.cumulative.len() - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bins_are_powers_of_two() {
        assert_eq!(bin_of(0), 0);
        assert_eq!(bin_of(1), 1);
        assert_eq!(bin_of(2), 2);
        assert_eq!(bin_of(3), 2);
        assert_eq!(bin_of(4), 3);
        assert_eq!(bin_of(1_105_228), 21);
        for b in 1..30 {
            let (lo, hi) = bin_edges(b);
            assert_eq!(bin_of(lo), b);
            assert_eq!(bin_of(hi), b);
            assert_eq!(bin_of(hi + 1), b + 1);
        }
        assert_eq!(bin_edges(0), (0, 0));
    }

    #[test]
    fn rng_is_deterministic_and_in_range() {
        let mut a = SplitMix64::new(7);
        let mut b = SplitMix64::new(7);
        for _ in 0..1000 {
            let x = a.below(13);
            assert_eq!(x, b.below(13));
            assert!(x < 13);
            let u = a.unit_open0();
            b.unit_open0();
            assert!(u > 0.0 && u <= 1.0);
        }
    }

    #[test]
    fn weighted_sampling_prefers_heavy_items() {
        let mut rng = SplitMix64::new(1);
        let w = [1.0, 1000.0, 1.0, 1.0];
        let mut hits = 0;
        for _ in 0..200 {
            if weighted_sample_without_replacement(&w, 1, &mut rng) == vec![1] {
                hits += 1;
            }
        }
        assert!(hits > 190, "{hits}");
        // k >= len returns everything, sorted.
        assert_eq!(
            weighted_sample_without_replacement(&w, 10, &mut rng),
            vec![0, 1, 2, 3]
        );
        let picker = WeightedPicker::new(&w);
        let mut counts = [0usize; 4];
        for _ in 0..10_000 {
            counts[picker.pick(&mut rng)] += 1;
        }
        assert!(counts[1] > 9_900, "{counts:?}");
    }
}
