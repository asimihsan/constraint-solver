// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn count(value: usize) -> TermCount {
    TermCount::try_from(value).expect("test term counts are small")
}

#[test]
fn an_in_range_objective_is_fitted_exactly() {
    let fit = ObjectiveFit::fit(1_000_i64, count(4));

    assert!(fit.is_exact());
    assert_eq!(fit.quantum(), 1_i64);
    assert_eq!(fit.total_bound().get(), 1_000_i32);
    assert_eq!(fit.absolute_error_bound(), 0_i64);
    assert_eq!(fit.fit_cost(750_i64).get(), 750_i32);
}

#[test]
fn an_over_range_objective_is_quantized_rather_than_refused() {
    // Exercise an aggregate larger than the solver domain.
    let total = i64::from(i32::MAX) * 8_i64;
    let fit = ObjectiveFit::fit(total, count(7));

    assert!(!fit.is_exact(), "an over-range objective must quantize");
    assert!(
        fit.total_bound().get() >= 0_i32,
        "the fitted aggregate must be a usable domain bound: {fit:?}"
    );
    assert!(
        fit.absolute_error_bound() > 0_i64,
        "an approximate fit must declare its error"
    );
}

#[test]
fn zero_stays_zero_and_nonzero_never_vanishes() {
    let fit = ObjectiveFit::fit(i64::MAX, count(16));

    assert_eq!(
        fit.fit_cost(0_i64).get(),
        0_i32,
        "no cost must stay distinguishable from least cost"
    );
    assert!(
        fit.fit_cost(1_i64).get() >= 1_i32,
        "a priced term must not be quantized out of the objective"
    );
}

#[test]
fn a_term_count_beyond_the_domain_is_a_cardinality_error() {
    // Distinct from a magnitude overflow on purpose: no quantum repairs it.
    let error = TermCount::try_from(usize::MAX).expect_err("usize::MAX cannot be indexed");

    assert_eq!(error, TermCountOutOfRange { count: usize::MAX });
}

/// Conformance law: fitting is TOTAL over magnitude.
///
/// All representable magnitudes fit. Term cardinality has a separate check.
#[test]
fn fitting_is_total_over_every_representable_magnitude() {
    for total in [
        0_i64,
        1_i64,
        i64::from(i32::MAX) - 1_i64,
        i64::from(i32::MAX),
        i64::from(i32::MAX) + 1_i64,
        0x3FFF_FFFF_FFFF_FFFF_i64,
        i64::MAX,
    ] {
        for terms in [0_usize, 1, 7, 4_096] {
            let fit = ObjectiveFit::fit(total, count(terms));
            assert!(
                fit.total_bound().get() >= 0_i32,
                "fit({total}, {terms}) produced an unusable bound: {fit:?}"
            );
        }
    }
}

/// Conformance law: the fitted aggregate is a sound domain bound.
///
/// The aggregate must dominate the SUM of the fitted terms, not one term.
///
/// The encoder declares the objective variable over `[0, total_bound]` and
/// posts `sum(terms) == objective`, so this is the property that decides
/// whether a real assignment can be represented. Asserting it per-term instead
/// -- as an earlier version of this law did -- cannot see the defect, because
/// `fit_cost` floors every nonzero term at 1 and those floors accumulate: a
/// partition of `total` into `count` parts fits to as much as
/// `total/q + count`. Declaring only `total/q` pruned assignments near the top
/// of the cost range, and could make a tightly-constrained problem report a
/// FALSE infeasibility.
#[test]
fn a_worst_case_partition_never_exceeds_the_fitted_aggregate() {
    let total = i64::from(i32::MAX) * 5_i64;
    let terms = 9_usize;
    let fit = ObjectiveFit::fit(total, count(terms));

    // The costly shape: one term carries almost the whole magnitude and the
    // rest are minimal, so every one of them takes the `.max(1)` floor.
    let mut parts = vec![1_i64; terms - 1];
    let floors = i64::try_from(terms - 1).expect("test term counts are small");
    parts.push(total - floors);

    let fitted_sum: i64 = parts
        .iter()
        .map(|raw| i64::from(fit.fit_cost(*raw).get()))
        .sum();
    assert!(
        fitted_sum <= i64::from(fit.total_bound().get()),
        "a feasible partition summed to {fitted_sum}, above the declared aggregate {}: {fit:?}",
        fit.total_bound().get()
    );
}

/// Conformance law: quantization is order-preserving.
///
/// Trading a crash for a silently mis-ranked candidate set would be a worse
/// bug than the one being fixed, so ranking must degrade (ties) rather than
/// invert.
#[test]
fn fitting_never_inverts_the_cost_order() {
    let fit = ObjectiveFit::fit(i64::from(i32::MAX) * 3_i64, count(11));
    let raws = [
        0_i64,
        1_i64,
        2_i64,
        97_i64,
        1_000_i64,
        10_000_000_i64,
        2_000_000_000_i64,
    ];

    let mut previous: Option<i64> = None;
    for raw in raws {
        if let Some(lower) = previous {
            assert!(
                fit.fit_cost(lower) <= fit.fit_cost(raw),
                "fitting inverted {lower} and {raw}: {fit:?}"
            );
        }
        previous = Some(raw);
    }
}

::proptest::proptest! {
    /// Property form of the totality law over the whole magnitude space.
    #[test]
    fn any_magnitude_and_term_count_fits(
        total in 0_i64..=i64::MAX,
        terms in 0_usize..8_192,
    ) {
        let fit = ObjectiveFit::fit(total, count(terms));
        ::proptest::prop_assert!(fit.total_bound().get() >= 0_i32);
        ::proptest::prop_assert!(fit.fit_cost(total) <= fit.total_bound());
    }

    /// Property form of the order-preservation law.
    #[test]
    fn fitting_is_monotone(
        total in 1_i64..=i64::MAX,
        terms in 0_usize..1_024,
        lower in 0_i64..=i64::MAX,
        delta in 0_i64..=i64::MAX,
    ) {
        let fit = ObjectiveFit::fit(total, count(terms));
        let higher = lower.saturating_add(delta);
        ::proptest::prop_assert!(fit.fit_cost(lower) <= fit.fit_cost(higher));
    }
}
