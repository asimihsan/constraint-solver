// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws for caller-scaled fractional destroy schedules.

#![allow(
    clippy::expect_used,
    reason = "law scaffolding fails loudly when generated non-zero inputs are invalid"
)]

mod support;

use std::num::{NonZeroU32, NonZeroUsize};

use constraint_solver_lns::{
    AcceptancePolicy, DestroySchedule, DeterministicRng, Engine, LnsProposer, Observers,
    RecordingRecorder, RunSequence, StoppingRule,
};
use proptest::prelude::{ProptestConfig, proptest};

use support::{BurnThenFailRepair, Countdown, budget, destroy_size, phase_work_budget};

fn nonzero_u32(value: u32) -> NonZeroU32 {
    NonZeroU32::new(value).expect("generated values are non-zero")
}

fn nonzero_usize(value: usize) -> NonZeroUsize {
    NonZeroUsize::new(value).expect("generated values are non-zero")
}

/// Independent oracle: for a fraction below one, compute quotient and
/// remainder explicitly; at or above one, the element-count clamp owns the
/// result. This does not use the production ceil operation.
fn expected_fractional_size(numerator: u32, denominator: u32, elements: usize) -> usize {
    if numerator >= denominator {
        return elements;
    }
    let product = u128::try_from(elements).unwrap_or(u128::MAX) * u128::from(numerator);
    let denominator_u128 = u128::from(denominator);
    let quotient = product.div_euclid(denominator_u128);
    let rounded = quotient + u128::from(product.rem_euclid(denominator_u128) != 0);
    usize::try_from(rounded).unwrap_or(elements).max(1)
}

/// The arithmetic law: exact ceil rounding, a one-element floor, and an
/// element-count ceiling agree with the independent quotient/remainder oracle.
fn fractional_size_matches_oracle(numerator: u32, denominator: u32, elements: usize) {
    let schedule = DestroySchedule::fraction(
        nonzero_u32(numerator),
        nonzero_u32(denominator),
        nonzero_usize(elements),
    );
    assert_eq!(
        schedule.next_size().get(),
        expected_fractional_size(numerator, denominator, elements),
        "fractional arithmetic must agree with the independent oracle",
    );
}

/// The scaling law: below one, adding one denominator-sized block of elements
/// adds exactly `numerator` destroyed elements. A constant schedule cannot
/// satisfy this translation identity.
fn fractional_size_scales_by_fraction_blocks(numerator: u32, denominator: u32, elements: usize) {
    let size = |element_count| {
        DestroySchedule::fraction(
            nonzero_u32(numerator),
            nonzero_u32(denominator),
            nonzero_usize(element_count),
        )
        .next_size()
        .get()
    };
    let larger = elements
        .saturating_add(usize::try_from(denominator).expect("generated denominators fit usize"));
    assert_eq!(
        size(larger),
        size(elements)
            .saturating_add(usize::try_from(numerator).expect("generated numerators fit usize")),
        "one denominator-sized block must add exactly one numerator-sized destroy block",
    );
}

/// The exact boundary law: `k / elements` produces `k`, so the fractional
/// schedule must replay a fixed schedule bit for bit through the engine.
fn exact_fraction_replays_fixed(seed: u64, elements: usize, fixed: usize) {
    let run = |schedule| {
        let mut runs = RunSequence::new();
        Engine::builder()
            .started(runs.start_run("fractional destroy replay"))
            .problem(Countdown)
            .proposer(LnsProposer::new(BurnThenFailRepair, ()))
            .observers(Observers::new(schedule, RecordingRecorder::default()))
            .initial(40)
            .budget(budget(24))
            .phase_work_budget(phase_work_budget(40, 24))
            .rng(DeterministicRng::new(seed))
            .stopping(StoppingRule::none())
            .acceptance(AcceptancePolicy::greedy())
            .build()
            .run_to_terminal()
    };
    let fraction = DestroySchedule::fraction(
        nonzero_u32(u32::try_from(fixed).expect("small generated fixed size")),
        nonzero_u32(u32::try_from(elements).expect("small generated element count")),
        nonzero_usize(elements),
    );
    let fraction_report = run(fraction);
    let fixed_report = run(DestroySchedule::fixed(destroy_size(fixed)));
    assert_eq!(
        fraction_report.recorder().events(),
        fixed_report.recorder().events(),
        "the exact fractional corner must preserve the whole event stream",
    );
    assert_eq!(
        fraction_report.cause, fixed_report.cause,
        "the exact fractional corner must preserve the terminal cause",
    );
    assert_eq!(
        fraction_report.best.state(),
        fixed_report.best.state(),
        "the exact fractional corner must preserve the best state",
    );
    assert_eq!(
        fraction_report.iterations, fixed_report.iterations,
        "the exact fractional corner must preserve iteration accounting",
    );
    assert_eq!(
        fraction_report.rng, fixed_report.rng,
        "the exact fractional corner must preserve RNG evidence",
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn fractional_arithmetic_obeys_the_ceil_and_clamp_law(
        numerator in 1_u32..=u32::MAX,
        denominator in 1_u32..=u32::MAX,
        elements in 1_usize..=usize::MAX,
    ) {
        fractional_size_matches_oracle(numerator, denominator, elements);
    }

    #[test]
    fn a_fixed_fraction_scales_by_whole_denominator_blocks(
        denominator in 2_u32..=1_000,
        numerator_seed in 1_u32..=1_000,
        elements in 1_usize..=1_000_000,
    ) {
        let numerator = numerator_seed.min(denominator - 1);
        fractional_size_scales_by_fraction_blocks(numerator, denominator, elements);
    }

    #[test]
    fn an_exact_fraction_replays_fixed_bit_for_bit(
        seed in 0_u64..1_000,
        elements in 1_usize..=32,
        candidate in 1_usize..=32,
    ) {
        let fixed = candidate.min(elements);
        exact_fraction_replays_fixed(seed, elements, fixed);
    }
}

#[test]
fn fractional_schedule_boundary_kats_are_exact() {
    fractional_size_matches_oracle(1, 8, 1);
    fractional_size_matches_oracle(1, 3, 24);
    fractional_size_matches_oracle(5, 4, 24);
}

#[test]
fn fractional_schedule_usize_max_boundary_is_exact() {
    let numerator = u32::MAX - 1;
    let denominator_u32 = u32::MAX;
    let schedule = DestroySchedule::fraction(
        nonzero_u32(numerator),
        nonzero_u32(denominator_u32),
        nonzero_usize(usize::MAX),
    );
    let denominator_usize = usize::try_from(denominator_u32).unwrap_or(usize::MAX);
    let expected = usize::MAX.saturating_sub(usize::MAX.div_euclid(denominator_usize));
    assert_eq!(
        schedule.next_size().get(),
        expected,
        "the full-width boundary must not overflow before ceil rounding",
    );
}
