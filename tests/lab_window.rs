//! H2: the single-window extract (`codecs::lab::window`).
//!
//! 1. For every width 0..=8 and every window 0..16, on random and edge-case groups,
//!    the scalar and AVX2 extracts both equal the matching 16 values of a full unpack
//!    (scalar kernel, the crate's reference) and of the original input.
//! 2. Regression for Parker's `single_unpack256_6` offset-10 bug
//!    (`~/lsp-work/patches/avx2_width6.patch`): at width 6 window 10 the value spans
//!    bits 12-15 of packed register 3 and bits 0-1 of register 4. Parker's arm took the
//!    top bits from register 3. The test builds a group where that mistake changes the
//!    answer, checks that a port of the buggy arm really gets it wrong (so the test can
//!    see the bug), and that our extracts get it right.

use codecs::lab::SplitMix64;
use codecs::lab::window::{Extract, LANES, extract_scalar};
use codecs::simdbp::Kernel;

const GL: usize = 256;

fn pack(values: &[u16; GL], width: usize) -> Vec<u16> {
    let mut words = vec![0u16; width * LANES];
    Kernel::Scalar.pack(LANES, width, values, &mut words);
    words
}

fn avx2() -> Option<Extract> {
    (Extract::best() == Extract::Avx2).then_some(Extract::Avx2)
}

fn check_group(values: &[u16; GL], width: usize, what: &str) {
    let words = pack(values, width);
    let mut full = [0u16; GL];
    Kernel::Scalar.unpack(LANES, width, &words, &mut full);
    assert_eq!(&full, values, "{what}: scalar unpack round trip");
    let mut out = [0xFFFFu16; LANES];
    for j in 0..LANES {
        let want = &values[j * LANES..(j + 1) * LANES];
        out.fill(0xFFFF);
        if width > 0 {
            extract_scalar(&words, width, j, &mut out);
            assert_eq!(&out[..], want, "{what}: scalar extract w={width} j={j}");
        }
        out.fill(0xFFFF);
        Extract::Scalar.run(&words, width, j, &mut out);
        assert_eq!(&out[..], want, "{what}: Scalar.run w={width} j={j}");
        if let Some(ex) = avx2() {
            out.fill(0xFFFF);
            ex.run(&words, width, j, &mut out);
            assert_eq!(&out[..], want, "{what}: AVX2 extract w={width} j={j}");
        }
    }
}

#[test]
fn every_width_every_window_roundtrips() {
    if avx2().is_none() {
        eprintln!("NOTE: no AVX2 on this CPU; only the scalar extract is checked");
    }
    let mut rng = SplitMix64::new(6);
    for width in 0..=8usize {
        let max = (1u32 << width) - 1;
        // All max, all zero, ramp, single nonzero per window, and random groups.
        let mut shapes: Vec<(String, [u16; GL])> = vec![
            ("max".into(), [max as u16; GL]),
            ("zero".into(), [0u16; GL]),
            (
                "ramp".into(),
                std::array::from_fn(|i| (i as u32 % (max + 1)) as u16),
            ),
            (
                "one per window".into(),
                std::array::from_fn(|i| if i % 17 == 0 { max as u16 } else { 0 }),
            ),
        ];
        for r in 0..50 {
            shapes.push((
                format!("random {r}"),
                std::array::from_fn(|_| (rng.next_u64() as u32 % (max + 1)) as u16),
            ));
        }
        for (what, g) in &shapes {
            check_group(g, width, what);
        }
    }
}

/// Port of the buggy `10 =>` arm of Parker's `single_unpack256_6` (hierarchical_pruning
/// @ fa0ede5, src/index/compress_simdbp.rs:1034-1040, Apache-2.0), in scalar form:
/// `(word3 >> 12) | (word3 << 4)`, masked to 6 bits, per lane.
// Kept in Parker's shift/OR form (it happens to be a rotate) so it reads like his code.
#[allow(clippy::manual_rotate)]
fn parker_original_w6_o10(words: &[u16]) -> [u16; LANES] {
    std::array::from_fn(|lane| {
        let w3 = words[3 * LANES + lane];
        ((w3 >> 12) | (w3 << 4)) & 63
    })
}

/// The same arm with the fix from avx2_width6.patch: top bits from word 4.
fn parker_fixed_w6_o10(words: &[u16]) -> [u16; LANES] {
    std::array::from_fn(|lane| {
        let (w3, w4) = (words[3 * LANES + lane], words[4 * LANES + lane]);
        ((w3 >> 12) | (w4 << 4)) & 63
    })
}

#[test]
fn width6_window10_reads_the_next_register() {
    // Value 10 of each lane = 0b110000 (top 2 bits set, low 4 clear); value 8 of each
    // lane (whose low bits the buggy arm would reuse) = 0. Everything else random.
    let mut rng = SplitMix64::new(10);
    let mut values: [u16; GL] = std::array::from_fn(|_| (rng.next_u64() % 64) as u16);
    for lane in 0..LANES {
        values[10 * LANES + lane] = 0b11_0000 | (lane as u16 & 0xF);
        values[8 * LANES + lane] = 0;
    }
    let words = pack(&values, 6);
    let want: [u16; LANES] = values[160..176].try_into().unwrap();

    // The test input exposes the bug: the original arm is wrong, the fixed one right.
    assert_ne!(
        parker_original_w6_o10(&words),
        want,
        "input must expose the bug"
    );
    assert_eq!(parker_fixed_w6_o10(&words), want);

    // Our extracts (no per-arm code) get it right.
    let mut out = [0u16; LANES];
    extract_scalar(&words, 6, 10, &mut out);
    assert_eq!(out, want, "scalar extract, width 6 window 10");
    if let Some(ex) = avx2() {
        out.fill(0xFFFF);
        ex.run(&words, 6, 10, &mut out);
        assert_eq!(out, want, "AVX2 extract, width 6 window 10");
    }
}
