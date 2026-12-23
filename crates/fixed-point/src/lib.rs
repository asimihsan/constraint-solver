// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic `I64F64` fixed-point kernels shared across the workspace.
//!
//! # This crate is frozen contract
//!
//! The kernels here back the versioned `dirichlet-ts/v1` operator-selection
//! scheme, whose raw bit encodings are contract: native and browser-wasm
//! targets must produce identical bits. **Changing an output value here is a
//! scheme break**, not a bug fix — it bumps the scheme label rather than
//! mutating in place. That constraint is inherited by every consumer, so a
//! caller that merely wants "a more accurate log" cannot get one by editing
//! this crate.
//!
//! Additive changes and internal rewrites must preserve every output bit.
//! The standalone crate runs the frozen vectors:
//!
//! ```text
//! cargo test --locked -p constraint-solver-fixed-point
//! ```
//!
//! The full solver separately checks native sampler known answers and
//! browser WebAssembly parity. Those checks require the full solver workspace.
//!
//! # Hazards this crate closes structurally
//!
//! - `fixed`'s `*` and `/` operators only `debug_assert!` on overflow and wrap
//!   silently in release. Every fixed multiply/divide goes through
//!   [`Fx::checked_mul`] / [`Fx::checked_div`], which return `None` instead.
//! - `fixed` mul truncates toward negative infinity while div rounds toward
//!   zero. The [`Fx::ln`] kernel avoids fixed division entirely, using exact
//!   `u128` integer division on raw bits; [`rational_cmp`] uses a widened
//!   256-bit product with no division at all.

#![no_std]
#![expect(
    clippy::min_ident_chars,
    reason = "the ln kernel and 128x128->256 multiply mirror the published \
              atanh-series and schoolbook-limb notation; single-letter names \
              (t, k, m, hi, lo) preserve the paper-to-code correspondence that \
              is the audit surface for this frozen contract"
)]
#![expect(
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    reason = "the ln kernel's exact u128 range-reduction division is \
              intentional and its truncation is part of the frozen contract"
)]

use core::cmp::Ordering;

use fixed::types::I64F64;

/// Fractional bit count of the frozen numeric type (`I64F64`).
pub const FRAC: u32 = 64;

/// Raw bit encoding of `1.0` in Q64.64.
pub const ONE_RAW: i128 = 1_i128 << FRAC;

/// Raw bit encoding of `0.5` in Q64.64.
pub const HALF_RAW: i128 = 1_i128 << (FRAC - 1);

/// Frozen round-to-nearest raw encoding of `ln(2)` at `FRAC = 64`.
///
/// Sourced from a 60-digit decimal oracle. Round-to-nearest (not floor) is
/// contract: floor-rounded `LN2` doubles worst-case error through accumulated
/// `k * LN2` bias in the range-reduction reconstruction.
pub const LN2_RAW_F64: i128 = 12_786_308_645_202_655_660;

/// Frozen constants belonging to the `dirichlet-ts/v1` sampler, not to
/// fixed-point arithmetic generally.
///
/// They live in this crate so the frozen bit set stays in one place, but behind
/// their own namespace so unrelated fixed-point work does not mistake a
/// Marsaglia–Tsang tuning value for a reusable math constant. Same freeze as
/// the rest of the crate.
pub mod sampler_constants {
    /// Frozen round-to-nearest raw encoding of `1/3` at `FRAC = 64`
    /// (Marsaglia–Tsang `d = alpha - 1/3`). `1/3` is not exactly representable
    /// in binary; these are the contract bits.
    pub const THIRD_RAW_F64: i128 = 6_148_914_691_236_517_205;

    /// Frozen round-to-nearest raw encoding of `0.0331` at `FRAC = 64`
    /// (Marsaglia–Tsang squeeze constant). Not exactly representable in binary;
    /// these are the contract bits.
    pub const C0331_RAW_F64: i128 = 610_587_228_839_786_158;
}

/// Fixed atanh-series term count for the `ln` kernel at `FRAC = 64`.
///
/// The reduced argument `t = (m - 1)/(m + 1)` lies in `[0, 1/3)`, so the term
/// ratio is at most `1/9`; 21 terms drive the truncated tail below
/// `2^-(FRAC + 2)`. Data-independent: the loop count never depends on input.
const LN_TERMS_F64: u32 = 21;

/// A frozen `I64F64` fixed-point value with checked, non-wrapping arithmetic.
///
/// Construction and accessors are bit-level (`from_bits`/`to_bits`); every
/// arithmetic method that can overflow returns `Option` so callers map
/// exhaustion of representable range to a typed error rather than a silent
/// wrap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fx(I64F64);

impl Fx {
    /// Wraps a raw Q64.64 bit pattern.
    #[inline]
    #[must_use]
    pub const fn from_bits(raw: i128) -> Self {
        Self(I64F64::from_bits(raw))
    }

    /// Returns the raw Q64.64 bit pattern.
    #[inline]
    #[must_use]
    pub const fn to_bits(self) -> i128 {
        self.0.to_bits()
    }

    /// Exact `0.0`.
    #[inline]
    #[must_use]
    pub const fn zero() -> Self {
        Self::from_bits(0)
    }

    /// Exact `1.0`.
    #[inline]
    #[must_use]
    pub const fn one() -> Self {
        Self::from_bits(ONE_RAW)
    }

    /// Exact `0.5`.
    #[inline]
    #[must_use]
    pub const fn half() -> Self {
        Self::from_bits(HALF_RAW)
    }

    /// Exact small integer as a fixed-point value.
    #[inline]
    #[must_use]
    pub fn from_small_int(value: i64) -> Self {
        Self::from_bits(i128::from(value) << FRAC)
    }

    /// Checked addition; `None` on `I64F64` range overflow.
    #[inline]
    #[must_use]
    pub fn checked_add(self, other: Self) -> Option<Self> {
        self.0.checked_add(other.0).map(Self)
    }

    /// Checked subtraction; `None` on `I64F64` range overflow.
    #[inline]
    #[must_use]
    pub fn checked_sub(self, other: Self) -> Option<Self> {
        self.0.checked_sub(other.0).map(Self)
    }

    /// Checked multiply (truncating toward negative infinity); `None` on
    /// overflow. Never the wrapping `*` operator.
    #[inline]
    #[must_use]
    pub fn checked_mul(self, other: Self) -> Option<Self> {
        self.0.checked_mul(other.0).map(Self)
    }

    /// Checked divide (rounding toward zero); `None` on overflow or zero
    /// divisor. Never the wrapping `/` operator.
    #[inline]
    #[must_use]
    pub fn checked_div(self, other: Self) -> Option<Self> {
        self.0.checked_div(other.0).map(Self)
    }

    /// Built-in fixed-point square root.
    ///
    /// Rounds **down**, not exactly; callers that need the distinction must
    /// account for it.
    ///
    /// # Panics
    ///
    /// Panics on negative input, unlike this type's other fallible operations,
    /// which return `None`. `fixed`'s negative-input check is a bare `panic!`,
    /// not a `debug_assert!`, so this fires in release builds too. The sampler's
    /// call sites all establish positivity first; a caller that cannot must
    /// check before calling.
    #[inline]
    #[must_use]
    pub const fn sqrt(self) -> Self {
        Self(self.0.sqrt())
    }

    /// In-house deterministic natural log; `None` when `self <= 0` (domain).
    ///
    /// **Frozen**: every returned bit pattern is `dirichlet-ts/v1` contract.
    /// Making this "more accurate" is a scheme break, not a bug fix — see the
    /// crate docs. `tests/known_answer.rs` pins these outputs exactly.
    #[inline]
    #[must_use]
    pub fn ln(self) -> Option<Self> {
        let raw = self.to_bits();
        if raw <= 0 {
            return None;
        }
        Some(Self::from_bits(ln_raw(raw)))
    }

    /// True when the value is strictly positive.
    #[inline]
    #[must_use]
    pub const fn is_positive(self) -> bool {
        self.to_bits() > 0
    }
}

/// In-house deterministic natural log on a positive raw Q64.64 bit pattern.
///
/// Method: `ilog2` range reduction to a mantissa `m` in `[1, 2)`, then the
/// atanh series `ln(m) = 2 * atanh(t)` with `t = (m - 1)/(m + 1)` in
/// `[0, 1/3)`. Chosen over CORDIC because it needs no angle table: the audit
/// surface is pure `u128` integer arithmetic plus one frozen constant, and the
/// iteration count is a compile-time constant.
///
/// All intermediates fit `u128`/`i128` by construction (see the module notes),
/// so bare integer operators are exact and target-independent here.
#[inline]
fn ln_raw(x_raw: i128) -> i128 {
    // Caller guarantees `x_raw > 0`; `Fx::ln` is the only entry point.
    let bits = u128::try_from(x_raw).unwrap_or(0_u128);
    let ilog = bits.ilog2(); // floor(log2(raw))
    let k = i128::from(ilog) - i128::from(FRAC);
    let m_raw: u128 = if ilog >= FRAC {
        bits >> (ilog - FRAC)
    } else {
        bits << (FRAC - ilog)
    };
    let one: u128 = 1_u128 << FRAC;
    let num = m_raw - one; // in [0, 2^FRAC)
    let den = m_raw + one; // in [2 * 2^FRAC, 3 * 2^FRAC)
    let t: u128 = (num << FRAC) / den; // FRAC fractional bits, exact truncating div
    let t2: u128 = (t * t) >> FRAC;
    let mut term = t;
    let mut acc = t;
    let mut index = 1_u32;
    while index < LN_TERMS_F64 {
        term = (term * t2) >> FRAC;
        acc += term / u128::from(2_u32 * index + 1_u32);
        index += 1_u32;
    }
    let ln_m = i128::try_from(acc << 1_u32).unwrap_or(i128::MAX);
    ln_m + k * LN2_RAW_F64
}

/// Full unsigned `128 x 128 -> 256`-bit multiply, as `(hi, lo)`.
///
/// Schoolbook decomposition into four `64 x 64 -> 128` limb products; every
/// intermediate fits `u128`, so bare operators are exact.
#[inline]
fn mul_u128_wide(a: u128, b: u128) -> (u128, u128) {
    let mask = u128::from(u64::MAX);
    let (a_hi, a_lo) = (a >> 64_u32, a & mask);
    let (b_hi, b_lo) = (b >> 64_u32, b & mask);
    let ll = a_lo * b_lo;
    let lh = a_lo * b_hi;
    let hl = a_hi * b_lo;
    let hh = a_hi * b_hi;
    let mid = (ll >> 64_u32) + (lh & mask) + (hl & mask);
    let lo = (mid << 64_u32) | (ll & mask);
    let hi = hh + (lh >> 64_u32) + (hl >> 64_u32) + (mid >> 64_u32);
    (hi, lo)
}

/// Compares the rationals `a/b` and `c/d` (with `b, d > 0`) exactly, without
/// division, so no rounding is introduced.
///
/// Signs are resolved first (the product signs follow `a` and `c` because
/// `b, d > 0`); equal-sign magnitudes compare via the unsigned `256`-bit
/// products `|a|*d` and `|c|*b` as lexicographic `(hi, lo)` tuples. Used to rank
/// arms by their sampled expected utility `(Num, Den)` without materializing the
/// quotient.
#[inline]
#[must_use]
pub fn rational_cmp(a: i128, b: i128, c: i128, d: i128) -> Ordering {
    let sign_left = a.signum();
    let sign_right = c.signum();
    if sign_left != sign_right {
        return sign_left.cmp(&sign_right);
    }
    let left = mul_u128_wide(a.unsigned_abs(), d.unsigned_abs());
    let right = mul_u128_wide(c.unsigned_abs(), b.unsigned_abs());
    let magnitude = left.cmp(&right);
    if sign_left < 0 {
        magnitude.reverse()
    } else {
        magnitude
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use proptest::prelude::*;

    use super::*;

    /// The frozen `ln` output bits are pinned in `tests/known_answer.rs`, which
    /// asserts exact equality. Nothing here may assert `ln` "close enough": a
    /// tolerance would admit precisely the silent scheme drift this crate exists
    /// to prevent.
    #[test]
    fn ln_is_none_outside_its_domain() {
        assert_eq!(Fx::zero().ln(), None);
        assert_eq!(Fx::from_small_int(-1).ln(), None);
    }

    #[test]
    fn rational_cmp_orders_across_and_within_signs() {
        // 1/2 < 2/3, without materializing either quotient.
        assert_eq!(rational_cmp(1, 2, 2, 3), Ordering::Less);
        assert_eq!(rational_cmp(2, 3, 1, 2), Ordering::Greater);
        assert_eq!(rational_cmp(1, 2, 2, 4), Ordering::Equal);
        assert_eq!(rational_cmp(-1, 2, 1, 2), Ordering::Less);
        // Negatives compare by magnitude reversed: -1/2 < -1/3.
        assert_eq!(rational_cmp(-1, 2, -1, 3), Ordering::Less);
    }

    /// Non-wrapping arithmetic is this type's reason to exist: `fixed`'s bare
    /// operators only `debug_assert!` on overflow and wrap silently in release,
    /// so a `checked_*` that returned a wrapped value instead of `None` would
    /// hand the sampler a plausible wrong number in exactly the build that
    /// ships.
    #[test]
    fn checked_arithmetic_reports_overflow_instead_of_wrapping() {
        let max = Fx::from_bits(i128::MAX);
        let min = Fx::from_bits(i128::MIN);
        let two = Fx::from_small_int(2);

        assert_eq!(max.checked_add(Fx::from_bits(1)), None);
        assert_eq!(min.checked_sub(Fx::from_bits(1)), None);
        assert_eq!(max.checked_mul(two), None);
        // `I64F64` holds ~9.2e18; squaring 2^32 overflows the integer half.
        assert_eq!(
            Fx::from_small_int(1_i64 << 32).checked_mul(Fx::from_small_int(1_i64 << 32)),
            None
        );
        assert_eq!(max.checked_div(Fx::half()), None);
    }

    #[test]
    fn checked_arithmetic_returns_values_in_range() {
        let two = Fx::from_small_int(2);
        let three = Fx::from_small_int(3);

        assert_eq!(two.checked_add(three), Some(Fx::from_small_int(5)));
        assert_eq!(three.checked_sub(two), Some(Fx::one()));
        assert_eq!(two.checked_mul(three), Some(Fx::from_small_int(6)));
        assert_eq!(
            three.checked_div(two),
            Some(Fx::one().checked_add(Fx::half()).expect("1.5 fits"))
        );
    }

    #[test]
    fn checked_div_by_zero_is_none() {
        assert_eq!(Fx::one().checked_div(Fx::zero()), None);
    }

    /// The property the sampler actually depends on: `rational_cmp` must agree
    /// with true rational order. Widening to `i128` makes the cross-product
    /// oracle exact for these `i64`-sized inputs.
    #[test]
    fn rational_cmp_matches_an_exact_cross_product_oracle() {
        proptest!(|(num_l in any::<i64>(), den_l in 1_i64.., num_r in any::<i64>(), den_r in 1_i64..)| {
            let (a, b) = (i128::from(num_l), i128::from(den_l));
            let (c, d) = (i128::from(num_r), i128::from(den_r));
            prop_assert_eq!(rational_cmp(a, b, c, d), (a * d).cmp(&(c * b)));
        });
    }

    /// Reaches the 256-bit path the oracle test above cannot.
    ///
    /// That oracle needs `a * d` to fit `i128`, which caps its operands at
    /// `i64` and leaves `mul_u128_wide`'s high limb always zero -- while the
    /// sampler's real comparisons run to roughly `2^135`. Scaling both
    /// numerators by the same positive `k` preserves rational order by
    /// construction, so it needs no wide oracle, and it pushes `|a| * d` past
    /// `2^128` where a carry bug in the schoolbook limbs would surface.
    #[test]
    fn rational_cmp_is_invariant_to_scaling_into_the_wide_path() {
        proptest!(|(
            num_l in any::<i64>(), den_l in 1_i64..,
            num_r in any::<i64>(), den_r in 1_i64..,
            scale in 1_i128..=(1_i128 << 70_u32),
        )| {
            let (a, b) = (i128::from(num_l), i128::from(den_l));
            let (c, d) = (i128::from(num_r), i128::from(den_r));
            // Skip draws whose scaled numerator does not fit `i128`: that would
            // overflow the *test's* own arithmetic, not the kernel's.
            let (Some(a_wide), Some(c_wide)) = (a.checked_mul(scale), c.checked_mul(scale)) else {
                return Ok(());
            };
            prop_assert_eq!(
                rational_cmp(a_wide, b, c_wide, d),
                rational_cmp(a, b, c, d)
            );
        });
    }

    /// `ln` must be non-decreasing; the sampler ranks arms with it, so an
    /// inversion would silently reorder them.
    ///
    /// Draws a base and a *small* delta rather than two independent values:
    /// two uniform draws over the full `i128` range land many orders of
    /// magnitude apart, where the `k * LN2` term satisfies the assertion
    /// trivially and the series never gets tested. Adjacent inputs are where an
    /// inversion could actually hide.
    #[test]
    fn ln_is_monotonic_between_adjacent_inputs() {
        proptest!(|(base in 1_i128..=(i128::MAX >> 1_u32), delta in 0_i128..=(1_i128 << 20_u32))| {
            let hi = base.saturating_add(delta);
            let ln_lo = Fx::from_bits(base).ln().expect("positive");
            let ln_hi = Fx::from_bits(hi).ln().expect("positive");
            prop_assert!(ln_lo <= ln_hi, "ln inverted between {} and {}", base, hi);
        });
    }

    /// Sweeps the `ilog2` reduction boundaries directly, where `m_raw`'s shift
    /// discards the most bits and a monotonicity break is most plausible.
    #[test]
    fn ln_is_monotonic_across_reduction_boundaries() {
        for exponent in 0_u32..=100 {
            let boundary = 1_i128 << exponent;
            let mut previous = Fx::from_bits(boundary.saturating_sub(2).max(1))
                .ln()
                .expect("positive");
            for offset in -1_i128..=2 {
                let Some(raw) = boundary.checked_add(offset).filter(|bits| *bits > 0) else {
                    continue;
                };
                let current = Fx::from_bits(raw).ln().expect("positive");
                assert!(
                    previous <= current,
                    "ln inverted at 2^{exponent} offset {offset}"
                );
                previous = current;
            }
        }
    }
}
