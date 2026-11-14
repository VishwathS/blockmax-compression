//! Single-window extract from one SIMDBP-packed group of 256 values (AVX2 layout).
//!
//! In the AVX2 layout (16 lanes, see `simdbp::kernel`), value `lane + 16 j` is the
//! `j`-th value of lane `lane`, so **window `j` of a group (values `16 j .. 16 j + 16`)
//! is exactly the `j`-th output register of the unpack**: one u16 per lane, in lane
//! order. At width `w` that value sits at bits `j w .. j w + w` of every lane's stream,
//! i.e. in packed register `k = j w / 16` at shift `s = j w % 16`, and, when
//! `s + w > 16`, its top bits are at the bottom of register `k + 1`.
//!
//! So one window costs 2 loads, 2 shifts, an OR and an AND, instead of unpacking all
//! 16 registers and copying one out (what Parker's `decompress_block` path and the
//! lab's `SimdBp256` do).
//!
//! Our own code (not copied from Parker). It computes the register and shift from the
//! formula above, for every (width, window), instead of a hand-written arm per pair.
//! That rules out the class of bug in Parker's `single_unpack256_6` offset 10
//! (`patches/avx2_width6.patch`): that arm read the top bits from register 3 instead
//! of register 4. `tests/lab_window.rs` has a regression test for exactly that case.
//!
//! The AVX2 path is branch-free: it always loads a second register, at
//! `min(k + 1, w - 1)` so it never reads past the group, and shifts it left by
//! `16 - s`. When the value does not cross (`s + w <= 16`) those bits land at bit
//! `>= w` and the mask drops them; when `s = 0` the shift count is 16 and `psllw`
//! gives zero.

/// Lanes (u16 per AVX2 register) and values per window.
pub const LANES: usize = 16;

/// Reference: window `j` (0..16) of a group packed at `width` (0..=8) bits.
/// `words` is the group's packed data, `16 × width` u16 words.
#[inline]
pub fn extract_scalar(words: &[u16], width: usize, j: usize, out: &mut [u16; LANES]) {
    assert!(width <= 8 && j < LANES, "width {width} window {j}");
    if width == 0 {
        out.fill(0);
        return;
    }
    assert!(words.len() >= width * LANES, "group too short");
    let bit = j * width;
    let (k, s) = (bit / 16, bit % 16);
    let mask = (1u32 << width) - 1;
    for (lane, o) in out.iter_mut().enumerate() {
        let mut v = u32::from(words[k * LANES + lane]) >> s;
        if s + width > 16 {
            v |= u32::from(words[(k + 1) * LANES + lane]) << (16 - s);
        }
        *o = (v & mask) as u16;
    }
}

/// AVX2 version of [`extract_scalar`] (same result for every input).
///
/// # Safety
/// The CPU must support AVX2, `1 <= width <= 8`, `j < 16`, and
/// `words.len() >= 16 × width`.
#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "avx2")]
pub unsafe fn extract_avx2(words: &[u16], width: usize, j: usize, out: &mut [u16; LANES]) {
    use std::arch::x86_64::*;
    debug_assert!((1..=8).contains(&width) && j < LANES && words.len() >= width * LANES);
    let bit = j * width;
    let (k, s) = (bit >> 4, bit & 15);
    let k2 = if k + 1 < width { k + 1 } else { width - 1 }; // compiles to cmov
    unsafe {
        let base = words.as_ptr();
        let lo = _mm256_loadu_si256(base.add(k * LANES) as *const __m256i);
        let hi = _mm256_loadu_si256(base.add(k2 * LANES) as *const __m256i);
        let v = _mm256_or_si256(
            _mm256_srl_epi16(lo, _mm_cvtsi32_si128(s as i32)),
            _mm256_sll_epi16(hi, _mm_cvtsi32_si128((16 - s) as i32)),
        );
        let mask = _mm256_set1_epi16(((1u32 << width) - 1) as i16);
        _mm256_storeu_si256(out.as_mut_ptr() as *mut __m256i, _mm256_and_si256(v, mask));
    }
}

/// Which extract to run; chosen once per row at encode time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extract {
    Scalar,
    Avx2,
}

impl Extract {
    /// AVX2 if this CPU has it, else scalar.
    pub fn best() -> Extract {
        #[cfg(target_arch = "x86_64")]
        if std::arch::is_x86_feature_detected!("avx2") {
            return Extract::Avx2;
        }
        Extract::Scalar
    }

    /// Window `j` of a group packed at `width` bits (0 = all zero).
    #[inline]
    pub fn run(self, words: &[u16], width: usize, j: usize, out: &mut [u16; LANES]) {
        if width == 0 {
            out.fill(0);
            return;
        }
        match self {
            Extract::Scalar => extract_scalar(words, width, j, out),
            Extract::Avx2 => {
                assert!(width <= 8 && j < LANES && words.len() >= width * LANES);
                #[cfg(target_arch = "x86_64")]
                // SAFETY: `Avx2` is only built by `best()` after detecting AVX2 (or by a
                // test that checked it); the length/range asserts are just above.
                unsafe {
                    extract_avx2(words, width, j, out)
                }
                #[cfg(not(target_arch = "x86_64"))]
                unreachable!()
            }
        }
    }
}
