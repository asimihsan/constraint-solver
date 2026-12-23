// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Fixed-point exponential-forgetting arithmetic for `integer-ucb-log2/v2`.
//!
//! This module freezes the exact integer arithmetic of discounted-UCB decay
//! (Garivier–Moulines style). All quantities are Q32 fixed point (one unit is
//! `2^-32`); the frozen rounding rules are part of the versioned scheme
//! contract and must never change in place — any byte or score change bumps
//! the scheme label instead.
//!
//! Frozen specification:
//!
//! - `ONE_Q32 = 2^32` represents `1.0`; `mul_q32(a, b) = floor(a * b / 2^32)`
//!   (per-multiplication floor truncation via a `u128` intermediate).
//! - The per-decision decay factor for half-life `h` decisions is
//!   `gamma_q32(h)` = the **largest** `g < 2^32` such that
//!   `pow_q32(g, h) <= 2^31`, where [`pow_q32`] is repeated squaring using
//!   `mul_q32` for every multiplication. This makes the materialized factor
//!   self-consistent with the runtime power path: after exactly `h` decayed
//!   decisions a statistic is at most half its starting value.
//! - `gamma^Δ` uses the same [`pow_q32`] repeated squaring
//!   (`pow_q32(g, 0) = ONE_Q32` is the exact identity).
//! - Unsigned decay floors: `decay_unsigned_q32(v, f) = floor(v * f / 2^32)`.
//! - Signed decay truncates toward zero: the magnitude is floored and the
//!   sign is reattached, mirroring the trunc-toward-zero empirical-mean rule
//!   of the v1 scoring spec.
//!
//! Floats, `as` casts, and silent saturation are forbidden; every reachable
//! intermediate fits `u128` by construction, so results are bit-identical on
//! native and browser-wasm targets.

use std::num::NonZeroU64;

/// Q32 fixed-point one: `2^32`.
pub const ONE_Q32: u64 = 1_u64 << 32_u32;

/// Q32 fixed-point one half: `2^31`.
pub const HALF_Q32: u64 = 1_u64 << 31_u32;

/// Floor-truncating Q32 multiply: `floor(a * b / 2^32)`.
///
/// At least one operand is always a decay factor bounded by [`ONE_Q32`], so
/// the `u128` product never overflows and the floored result never exceeds
/// the larger operand; the fallbacks below are structurally unreachable and
/// exist only to keep the arithmetic visibly total.
fn mul_q32(left: u64, right: u64) -> u64 {
    let wide = u128::from(left)
        .checked_mul(u128::from(right))
        .map_or(u128::MAX, |product| product >> 32_u32);
    u64::try_from(wide).unwrap_or(u64::MAX)
}

/// Q32 power by repeated squaring with floor truncation per multiplication.
///
/// `pow_q32(base, 0)` is exactly [`ONE_Q32`]. Once the running product
/// truncates to zero it stays zero, so fully decayed statistics reach exact
/// zero in finitely many decisions.
#[must_use]
pub fn pow_q32(base: u64, exponent: u64) -> u64 {
    let mut result = ONE_Q32;
    let mut square = base;
    let mut remaining = exponent;
    while remaining > 0 {
        if remaining & 1_u64 == 1_u64 {
            result = mul_q32(result, square);
        }
        remaining >>= 1_u32;
        if remaining > 0 {
            square = mul_q32(square, square);
        }
        if result == 0 {
            return 0;
        }
    }
    result
}

/// Materializes the frozen per-decision decay factor `2^(-1/h)` in Q32.
///
/// Returns the largest `g < 2^32` with `pow_q32(g, h) <= 2^31`. The search is
/// integer-only binary search over the Q32 range; [`pow_q32`] is monotone
/// nondecreasing in its base (floor multiplication is monotone), so the
/// predicate is monotone and the search is exact. For `h = 1` this yields
/// exactly [`HALF_Q32`].
#[must_use]
pub fn gamma_q32_for_half_life(half_life_decisions: NonZeroU64) -> u64 {
    let half_life = half_life_decisions.get();
    let mut low = 0_u64;
    let mut high = ONE_Q32.saturating_sub(1);
    while low < high {
        // Bias the midpoint upward so the loop converges on the largest
        // satisfying value instead of oscillating.
        let midpoint = low
            .checked_add(high.saturating_sub(low).saturating_add(1) >> 1_u32)
            .unwrap_or(high);
        if pow_q32(midpoint, half_life) <= HALF_Q32 {
            low = midpoint;
        } else {
            high = midpoint.saturating_sub(1);
        }
    }
    low
}

/// Applies a Q32 decay factor to an unsigned Q32 statistic (floor).
#[must_use]
pub fn decay_unsigned_q32(value: u64, factor_q32: u64) -> u64 {
    mul_q32(value, factor_q32)
}

/// Applies a Q32 decay factor to a signed Q32 statistic, truncating toward
/// zero (the magnitude is floored and the sign reattached).
#[must_use]
pub fn decay_signed_q32(value: i64, factor_q32: u64) -> i64 {
    let magnitude = value.unsigned_abs();
    let decayed = mul_q32(magnitude, factor_q32);
    let bounded = i64::try_from(decayed).unwrap_or(i64::MAX);
    if value < 0 {
        bounded.checked_neg().unwrap_or(i64::MIN)
    } else {
        bounded
    }
}
