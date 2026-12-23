// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Geometric mean of normalized per-fixture ratios.
//!
//! The report ranks policies by averaging per-fixture ratios, and the choice of
//! average is not cosmetic. Fleming & Wallace (1986) showed the arithmetic mean
//! of normalized ratios is **reference-dependent**: it depends on which policy
//! happened to be the per-cell best, so adding an unrelated policy to a protocol
//! can reorder the policies already in it. The geometric mean is invariant to
//! that choice — rescaling every ratio in a fixture by any positive constant
//! scales every policy's geomean by the same constant and leaves the ranking
//! alone. That is the property this module exists to buy.
//!
//! # The invariance is exact in real arithmetic, not in this implementation
//!
//! Ratios reach the geomean already truncated to integer per mille, and
//! [`invert_ln`] rounds again on the way out. Two policies whose geomeans differ
//! by about one per mille can therefore still swap when the reference changes:
//! `A = [64, 62, 55]` against `B = [50, 74, 59]` summarizes to 1086 vs 1085, and
//! admitting an unrelated `C = [68, 33, 4]` to the protocol makes it 3209 vs
//! 3210. A random search finds this in roughly 71 of `400_000` trials. The
//! quantization window is ~1 per mille rather than the arithmetic mean's
//! unbounded one, so this narrows the defect by orders of magnitude instead of
//! removing it. [`outcomes`](crate::outcomes) therefore counts a gap that small
//! as a tie rather than a win -- see `TIE_BAND_PER_MILLE` -- because the win
//! count is what the report's claim rests on and rounding must not be allowed
//! to manufacture it.
//!
//! # Why log space
//!
//! The direct product overflows almost immediately: ratios are unbounded above
//! (see [`ZERO_BASELINE_RATIO`](crate::aggregate) for why a ceiling would defeat
//! the invariance), and even at a modest `10_000` per mille `10_000^N` passes
//! `u128::MAX` (~3.4e38) by N = 10 fixtures. Log space is not an optimization
//! here, it is the only representable option: `ln` of a ratio grows to ~14 even
//! at a millionfold spread, so the sum reaches ~140k across `10_000` fixtures
//! against `I64F64`'s ±9.2e18. It cannot overflow at any protocol size we could
//! execute -- the real protocol is 7 fixtures.
//!
//! # Why no `exp`
//!
//! Ranking never needs one: `exp` is monotone, so ordering by `geomean` and
//! ordering by `mean(ln x)` are the same ordering. `exp` is only needed to
//! render a comparable per-mille number for the report, and `ln` inverts itself
//! by binary search — monotone, so ~14 probes pin the answer over the ratio
//! range. That avoids adding an `exp` kernel to
//! [`constraint_solver_fixed_point`], which is frozen `dirichlet-ts/v1`
//! contract: consuming its `ln` is free, but growing it is a scheme concern.

#![allow(
    clippy::redundant_pub_crate,
    reason = "This private module's items are crate-internal report plumbing, \
              not re-exported; `pub(crate)` states that intent and `pub` would \
              instead trip `unreachable_pub`."
)]

use constraint_solver_fixed_point::Fx;

/// Geometric mean of `values`, in the same per-mille units as its inputs.
///
/// `None` when `values` is empty or contains a non-positive ratio (`ln`'s
/// domain). Callers get the per-cell normalized means, which are bounded below
/// by parity (1000) because the baseline is the cell minimum, so the `None`
/// path is defensive rather than expected.
///
/// The result is the nearest integer per mille, not a truncation: the caller
/// compares these across policies, and a floor would bias every policy toward
/// looking better by up to one unit.
pub(crate) fn geometric_mean_per_mille(values: &[u64]) -> Option<u64> {
    let count = i64::try_from(values.len()).ok()?;
    if count == 0 {
        return None;
    }

    let mut total = Fx::zero();
    for &value in values {
        let term = Fx::from_small_int(i64::try_from(value).ok()?).ln()?;
        total = total.checked_add(term)?;
    }
    let mean = total.checked_div(Fx::from_small_int(count))?;

    Some(invert_ln(mean, values))
}

/// Smallest and largest ratio in `values`, which bound the geometric mean.
///
/// The geomean of a set always lies within its own range, so seeding the search
/// from the extremes keeps it correct for any input rather than hard-coding the
/// report's usual `1000..=10_000` window.
fn search_bounds(values: &[u64]) -> (u64, u64) {
    let lo = values.iter().copied().min().unwrap_or(1).max(1);
    let hi = values.iter().copied().max().unwrap_or(1).max(1);
    (lo, hi)
}

/// Inverts `ln` by binary search: the largest integer whose log does not exceed
/// `target`, then rounded to whichever neighbour is actually closer.
///
/// `ln` is monotone, so it is its own comparator here and no `exp` is needed.
fn invert_ln(target: Fx, values: &[u64]) -> u64 {
    let (mut lo, mut hi) = search_bounds(values);
    while lo < hi {
        // Bias the midpoint up so `lo = mid` cannot spin on a two-value window.
        let mid = lo
            .saturating_add(hi.saturating_sub(lo).div_euclid(2))
            .saturating_add(1);
        if ln_of(mid).is_some_and(|value| value <= target) {
            lo = mid;
        } else {
            hi = mid.saturating_sub(1);
        }
    }

    // `lo` is the floor; take `lo + 1` when the target sits nearer to it.
    let (Some(at_lo), Some(at_next)) = (ln_of(lo), ln_of(lo.saturating_add(1))) else {
        return lo;
    };
    match (target.checked_sub(at_lo), at_next.checked_sub(target)) {
        (Some(below), Some(above)) if above < below => lo.saturating_add(1),
        _ => lo,
    }
}

/// `ln` of a per-mille ratio, or `None` outside the kernel's domain.
fn ln_of(value: u64) -> Option<Fx> {
    Fx::from_small_int(i64::try_from(value).ok()?).ln()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::PER_MILLE;

    /// Upper bound for generated ratios. Ratios are unbounded in production
    /// now that the cap is gone, so this is the test's own reach -- a
    /// thousandfold spread, far past anything a real fixture produces -- not a
    /// property of the code under test.
    const RATIO_CEILING: u64 = 1_000_000;

    /// Two policies over two fixtures, as raw (unnormalized) costs. Policy A
    /// wins fixture 0 by 10x and loses fixture 1 by 3.3x, which is the shape
    /// that makes the two averages disagree.
    ///
    /// `B`'s second fixture is deliberately not `100`: at `[100, 100]` both
    /// policies summarize to a geomean of exactly 1000 under *both* references
    /// (`sqrt(10_000 * 100) == 1000`), so the ranking assertion below would
    /// reduce to `false == false` and hold for an implementation that returned
    /// parity unconditionally. A tie has no ranking to preserve.
    const POLICY_A: [u64; 2] = [10, 1000];
    const POLICY_B: [u64; 2] = [100, 300];

    /// Normalizes `raw` per fixture against `reference`, the way the report
    /// does: divide by the cell's chosen best, scaled to per mille.
    fn normalize_by(raw: &[u64; 2], reference: &[u64; 2]) -> [u64; 2] {
        [
            (raw[0] * PER_MILLE).div_euclid(reference[0]),
            (raw[1] * PER_MILLE).div_euclid(reference[1]),
        ]
    }

    /// The whole reason this module exists. Fleming & Wallace (1986): the
    /// geometric mean of ratios does not care which policy the fixture happened
    /// to normalize against, so rescaling a fixture's ratios by a constant
    /// scales every policy's summary by that same constant and preserves the
    /// ranking. The arithmetic mean does not have this property -- see
    /// `arithmetic_mean_ranking_inverts_under_renormalization` below, which
    /// pins the defect this replaces.
    #[test]
    fn geometric_mean_ranking_survives_renormalization() {
        let summarize = |raw, reference| {
            geometric_mean_per_mille(&normalize_by(raw, reference)).expect("positive ratios")
        };
        let (a_under_a, b_under_a) = (
            summarize(&POLICY_A, &POLICY_A),
            summarize(&POLICY_B, &POLICY_A),
        );
        let (a_under_b, b_under_b) = (
            summarize(&POLICY_A, &POLICY_B),
            summarize(&POLICY_B, &POLICY_B),
        );

        // A genuinely outranks B -- assert the order itself, not the agreement
        // of two booleans, so neither a tie nor a constant can satisfy this.
        assert!(
            a_under_a < b_under_a,
            "A should outrank B under A's own reference: {a_under_a} vs {b_under_a}"
        );
        assert!(
            a_under_b < b_under_b,
            "A should still outrank B once B sets the reference: {a_under_b} vs {b_under_b}"
        );
    }

    /// Documents the defect the geometric mean removes: the same two policies,
    /// summarized by an arithmetic mean, swap places purely because the
    /// normalization reference changed. Nothing about the policies changed.
    #[test]
    fn arithmetic_mean_ranking_inverts_under_renormalization() {
        let summarize = |raw, reference| {
            let ratios = normalize_by(raw, reference);
            (ratios[0] + ratios[1]).div_euclid(2)
        };
        let (a_under_a, b_under_a) = (
            summarize(&POLICY_A, &POLICY_A),
            summarize(&POLICY_B, &POLICY_A),
        );
        let (a_under_b, b_under_b) = (
            summarize(&POLICY_A, &POLICY_B),
            summarize(&POLICY_B, &POLICY_B),
        );

        assert_ne!(
            a_under_a < b_under_a,
            a_under_b < b_under_b,
            "expected the arithmetic mean to invert under renormalization"
        );
    }

    #[test]
    fn geometric_mean_of_equal_ratios_is_that_ratio() {
        assert_eq!(geometric_mean_per_mille(&[1000, 1000, 1000]), Some(1000));
        assert_eq!(geometric_mean_per_mille(&[2500, 2500]), Some(2500));
    }

    #[test]
    fn geometric_mean_of_a_single_ratio_is_itself() {
        assert_eq!(geometric_mean_per_mille(&[1234]), Some(1234));
    }

    /// The classic case: geomean of 1000 and 4000 is 2000, not the arithmetic
    /// 2500. Exact because 2000^2 == 1000 * 4000.
    #[test]
    fn geometric_mean_is_the_square_root_of_the_product_for_two_values() {
        assert_eq!(geometric_mean_per_mille(&[1000, 4000]), Some(2000));
        assert_eq!(geometric_mean_per_mille(&[1000, 9000]), Some(3000));
    }

    /// A wide spread is where the two means differ most, and where a
    /// single-fixture spike would otherwise carry the average.
    #[test]
    fn geometric_mean_resists_a_single_wide_outlier() {
        // One fixture 10x worse, three at parity.
        let ratios = [1000_u64, 1000, 1000, 10_000];
        let geometric = geometric_mean_per_mille(&ratios).expect("positive");
        let arithmetic = ratios.iter().sum::<u64>().div_euclid(4);

        // Arithmetic mean is dragged to 3250; geomean stays near parity.
        assert_eq!(arithmetic, 3250);
        assert!(
            geometric < arithmetic,
            "geomean {geometric} should sit below the outlier-dragged arithmetic mean {arithmetic}"
        );
        // 10000^(1/4) * 1000 == 1778 (to the nearest per mille).
        assert_eq!(geometric, 1778);
    }

    proptest! {
        /// Pins the *value*, not just the range: an independent `f64` reference
        /// over the report's real ratio domain. The fixed-point path exists for
        /// cross-target bit-identity, which `f64` cannot promise -- but nothing
        /// here is frozen contract, so in test code `f64` is exactly the
        /// independent oracle this needs.
        ///
        /// Tolerance is 0.51, not 1.0, and the tightness is the point: nearest
        /// rounding cannot stray past 0.5, while a floor would reach ~1.0. A
        /// +/-1 window would accept a truncating implementation and leave
        /// [`invert_ln`]'s rounding step -- the only reason this is
        /// nearest-integer -- uncovered.
        ///
        /// The extra 0.01 is not slop for kernel error (that is ~1e-19). It
        /// covers a real semantic gap: [`invert_ln`] rounds to the nearest
        /// neighbour *in log space*, whose boundary is the geometric midpoint
        /// `sqrt(g * (g + 1))`, while this oracle rounds in linear space at
        /// `g + 0.5`. The geometric midpoint is the lower of the two, so the
        /// two can disagree by up to `0.5 + (g + 0.5 - sqrt(g * (g + 1)))`.
        /// That excess is ~`1 / (8g)`, so it is worst at the smallest ratio and
        /// peaks at 0.50013 for `g` = 1000; every larger ratio is tighter.
        /// 0.51 clears it with margin and still rejects a floor.
        #[test]
        fn geometric_mean_tracks_an_independent_float_reference(
            ratios in prop::collection::vec(PER_MILLE..=RATIO_CEILING, 1..=64)
        ) {
            let computed = geometric_mean_per_mille(&ratios).expect("ratios are positive");

            // `u32::try_from` keeps every widening lossless (`f64::from` has no
            // u64 impl precisely because that conversion is not), so the oracle
            // needs no `as` cast to reach f64.
            let to_f64 = |value: u64| -> f64 {
                f64::from(u32::try_from(value).expect("bounded by RATIO_CEILING"))
            };
            let count = f64::from(u32::try_from(ratios.len()).expect("at most 64"));

            #[expect(
                clippy::float_arithmetic,
                reason = "The crate bans floats because shipped paths must be \
                          bit-identical across native and wasm. This is test-only \
                          oracle code whose whole value is being an implementation \
                          the fixed-point path shares no arithmetic with."
            )]
            let reference = {
                let sum: f64 = ratios.iter().copied().map(|ratio| to_f64(ratio).ln()).sum();
                (sum / count).exp()
            };

            #[expect(
                clippy::float_arithmetic,
                reason = "Comparing against the oracle above; same rationale."
            )]
            let delta = to_f64(computed) - reference;

            prop_assert!(
                delta.abs() <= 0.51_f64,
                "geomean {computed} strayed from the float reference {reference:.4} \
                 by {delta:.4} on {ratios:?}"
            );
        }
    }

    #[test]
    fn empty_input_has_no_geometric_mean() {
        assert_eq!(geometric_mean_per_mille(&[]), None);
    }

    /// `ln(0)` is undefined, so a non-positive ratio has no geometric mean
    /// rather than a silently substituted one.
    #[test]
    fn a_zero_ratio_has_no_geometric_mean() {
        assert_eq!(geometric_mean_per_mille(&[1000, 0]), None);
    }

    /// Spans the uncapped domain at protocol sizes past where a product path
    /// would overflow `u128`.
    #[test]
    fn geometric_mean_stays_within_the_ratio_range_it_summarizes() {
        for count in 1_usize..=64 {
            let ratios: Vec<u64> = (0..count)
                .map(|index| {
                    1000 + (u64::try_from(index).unwrap_or(0) * 15_137).rem_euclid(999_001)
                })
                .collect();
            let geometric = geometric_mean_per_mille(&ratios).expect("positive ratios");
            let lo = ratios.iter().copied().min().unwrap_or(0);
            let hi = ratios.iter().copied().max().unwrap_or(0);
            assert!(
                (lo..=hi).contains(&geometric),
                "geomean {geometric} escaped [{lo}, {hi}] at count {count}"
            );
        }
    }
}
