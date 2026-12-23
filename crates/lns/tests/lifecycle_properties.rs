// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The lifecycle laws, universally quantified: proptest searches seeds,
//! budgets, starting states, and grant partitions for a counterexample and
//! shrinks any it finds. The example-based tests in `lifecycle_laws.rs` stay
//! as readable known-answer anchors; these establish the laws hold
//! everywhere. The shared fixture is in `support/`.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]

mod support;

use proptest::prelude::{
    ProptestConfig, any, prop_assert, prop_assert_eq, prop_assert_ne, proptest,
};

use constraint_solver_lns::{
    AcceptanceOutcome as Outcome, DeterministicRng, LifecycleEvent, ReproducibleRng as _,
    TerminalCause, TransactionEvent, TransactionOutcome,
};

use support::{Countdown, RandomPassStep, RandomStep, StepDown, lns_step_down, run_with_grants};

fn transactions<'events>(
    events: &'events [LifecycleEvent<&'static str, Countdown>],
) -> Vec<&'events TransactionEvent<Countdown>> {
    events
        .iter()
        .filter_map(|event| match event {
            LifecycleEvent::Transaction(transaction) => Some(transaction.as_ref()),
            LifecycleEvent::Start(_) | LifecycleEvent::Terminal(_) => None,
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// The grant-split replay law, over ANY partition: however the driver
    /// slices the budget into installments, the event stream, terminal,
    /// and RNG evidence are identical to the single-grant run.
    #[test]
    fn any_grant_split_replays_identically_to_a_single_grant(
        seed in any::<u64>(),
        initial in 0_u32..=32,
        total in 1_u64..=48,
        splits in proptest::collection::vec(1_u64..=8, 1..=48),
    ) {
        let mut schedule = splits;
        // Guarantee the schedule covers the whole budget.
        schedule.push(total);
        let (single_events, single_report) =
            run_with_grants(RandomStep, initial, total, &[total], seed);
        let (split_events, split_report) =
            run_with_grants(RandomStep, initial, total, &schedule, seed);
        prop_assert_eq!(single_events, split_events);
        prop_assert_eq!(&single_report.cause, &split_report.cause);
        prop_assert_eq!(single_report.iterations, split_report.iterations);
        prop_assert_eq!(single_report.best.score(), split_report.best.score());
        prop_assert_eq!(single_report.current.score(), split_report.current.score());
        prop_assert_eq!(single_report.rng, split_report.rng);
    }

    /// The grant-split replay law through exhaustion, with a proposer that
    /// burns an RNG draw on every call including the exhausting one:
    /// however the driver slices the budget, the run exhausts at the same
    /// point with identical events and identical RNG evidence, and the
    /// draw count exceeds the iteration count by exactly the final call,
    /// pinning that `draws` measures stream consumption, not work.
    #[test]
    fn grant_split_replay_holds_through_draw_burning_failures(
        seed in any::<u64>(),
        initial in 0_u32..=24,
        destroy_elements in 1_usize..=4,
        extra in 1_u64..=16,
        splits in proptest::collection::vec(1_u64..=8, 1..=48),
    ) {
        let total = u64::from(initial).saturating_add(extra);
        let mut schedule = splits;
        // Guarantee the schedule covers the whole budget.
        schedule.push(total);
        let (single_events, single_report) = run_with_grants(
            lns_step_down(destroy_elements), initial, total, &[total], seed,
        );
        let (split_events, split_report) = run_with_grants(
            lns_step_down(destroy_elements), initial, total, &schedule, seed,
        );
        prop_assert_eq!(single_events, split_events);
        prop_assert_eq!(&single_report.cause, &split_report.cause);
        prop_assert_eq!(single_report.iterations, split_report.iterations);
        prop_assert_eq!(single_report.best.score(), split_report.best.score());
        prop_assert_eq!(&single_report.rng, &split_report.rng);
        // Non-vacuity: the spare budget reaches failed repair work, which is
        // visible and charged rather than producer-authored terminal state.
        prop_assert_eq!(&single_report.cause, &TerminalCause::BudgetExhausted);
        prop_assert_eq!(
            split_report.rng.draws,
            u128::from(single_report.iterations),
        );
    }

    /// The grant-split replay law through charged passes, with a proposer
    /// that draws every call and passes on roughly half of them: however the
    /// driver slices the budget, the interleaving of passed and decided
    /// events, the terminal, and the RNG evidence are identical; and every
    /// iteration is charged, pass or not, so the run always ends in budget
    /// exhaustion with the event count equal to the budget.
    #[test]
    fn grant_split_replay_holds_through_charged_passes(
        seed in any::<u64>(),
        initial in 0_u32..=32,
        total in 1_u64..=48,
        splits in proptest::collection::vec(1_u64..=8, 1..=48),
    ) {
        let mut schedule = splits;
        // Guarantee the schedule covers the whole budget.
        schedule.push(total);
        let (single_events, single_report) =
            run_with_grants(RandomPassStep, initial, total, &[total], seed);
        let (split_events, split_report) =
            run_with_grants(RandomPassStep, initial, total, &schedule, seed);
        prop_assert_eq!(&single_events, &split_events);
        prop_assert_eq!(&single_report.cause, &split_report.cause);
        prop_assert_eq!(single_report.iterations, split_report.iterations);
        prop_assert_eq!(&single_report.rng, &split_report.rng);
        // Pass charging: never exhausts, so the budget is consumed exactly,
        // pass or decide alike, and every charged iteration is visible.
        prop_assert_eq!(single_report.cause, TerminalCause::BudgetExhausted);
        prop_assert_eq!(single_report.iterations, total);
        prop_assert_eq!(
            u64::try_from(transactions(&single_events).len()).expect("event counts fit u64"),
            total
        );
        // Non-vacuity, exact per case: RandomPassStep passes precisely when
        // the engine stream's next_bool is true and the engine draws
        // nothing itself, so the pass pattern must equal a replayed oracle
        // stream. Three reviewers found the law green for an all-decided
        // stream without this; the oracle also pins ordinal density.
        let mut oracle = DeterministicRng::new(seed);
        for (index, event) in transactions(&single_events).iter().enumerate() {
            let ordinal = u64::try_from(index).expect("event indexes fit u64");
            prop_assert_eq!(event.transaction.get(), ordinal);
            prop_assert_eq!(
                matches!(event.outcome, TransactionOutcome::Passed(_)),
                oracle.next_bool(),
                "the pass pattern must replay the seed's draw sequence",
            );
        }
    }

    /// Work conservation: an always-proposing run consumes exactly its
    /// budget, one event per iteration, ordinals dense from one.
    #[test]
    fn an_always_proposing_run_consumes_exactly_the_budget(
        seed in any::<u64>(),
        initial in 0_u32..=32,
        total in 1_u64..=48,
    ) {
        let (events, report) = run_with_grants(RandomStep, initial, total, &[total], seed);
        prop_assert_eq!(report.cause, TerminalCause::BudgetExhausted);
        prop_assert_eq!(report.iterations, total);
        prop_assert_eq!(
            u64::try_from(transactions(&events).len()).expect("event counts fit u64"),
            total
        );
        for (index, event) in transactions(&events).iter().enumerate() {
            let ordinal = u64::try_from(index).expect("event indexes fit u64");
            prop_assert_eq!(event.transaction.get(), ordinal);
        }
    }

    /// Greedy semantics reconstructed from the event stream alone: every
    /// outcome is consistent with the scores before and after it, on any
    /// trajectory.
    #[test]
    fn greedy_semantics_are_consistent_with_the_event_stream(
        seed in any::<u64>(),
        initial in 0_u32..=32,
        total in 1_u64..=48,
    ) {
        let (events, _report) = run_with_grants(RandomStep, initial, total, &[total], seed);
        let mut current_before = Countdown::evaluate(initial);
        let mut best_before = current_before;
        for event in transactions(&events) {
            let TransactionOutcome::Decided(decided) = &event.outcome else {
                panic!("RandomStep proposes a candidate every iteration");
            };
            prop_assert_ne!(
                decided.acceptance,
                Outcome::AcceptedNonImproving,
                "greedy acceptance must never accept a non-improving move",
            );
            prop_assert_ne!(
                decided.acceptance,
                Outcome::ImprovedCurrent,
                "under greedy acceptance current equals best, so a candidate \
                 that beats current necessarily beats best",
            );
            let current = Countdown::evaluate(decided.current.key);
            match decided.acceptance {
                Outcome::NewBest => {
                    prop_assert!(decided.candidate_score < best_before);
                    prop_assert_eq!(current, decided.candidate_score);
                    prop_assert_eq!(decided.best_score, decided.candidate_score);
                }
                // Unreachable under greedy acceptance (negative controls
                // above); the arms stay as the semantic specification for
                // acceptance policies where current diverges from best.
                Outcome::ImprovedCurrent => {
                    prop_assert!(decided.candidate_score < current_before);
                    prop_assert!(decided.candidate_score >= best_before);
                    prop_assert_eq!(current, decided.candidate_score);
                    prop_assert_eq!(decided.best_score, best_before);
                }
                Outcome::AcceptedNonImproving => {}
                Outcome::Rejected => {
                    prop_assert!(decided.candidate_score >= current_before);
                    prop_assert_eq!(current, current_before);
                    prop_assert_eq!(decided.best_score, best_before);
                }
            }
            current_before = current;
            best_before = decided.best_score;
        }
    }

    /// Best-so-far never worsens, bounds current at every event, and the
    /// report's best is the last promoted best.
    #[test]
    fn best_bounds_current_and_never_worsens_on_any_trajectory(
        seed in any::<u64>(),
        initial in 0_u32..=32,
        total in 1_u64..=48,
    ) {
        let (events, report) = run_with_grants(RandomStep, initial, total, &[total], seed);
        let mut previous_best = Countdown::evaluate(initial);
        for event in transactions(&events) {
            let TransactionOutcome::Decided(decided) = &event.outcome else {
                panic!("RandomStep proposes a candidate every iteration");
            };
            let current = Countdown::evaluate(decided.current.key);
            prop_assert!(decided.best_score <= current);
            prop_assert!(decided.best_score <= decided.candidate_score);
            prop_assert!(decided.best_score <= previous_best);
            previous_best = decided.best_score;
        }
        prop_assert_eq!(report.best.score(), previous_best);
    }

    /// Unavailability arithmetic: after reaching the feasible floor, every
    /// unavailable selection remains a visible charged pass.
    #[test]
    fn unavailable_phases_charge_exactly_the_remaining_budget(
        seed in any::<u64>(),
        initial in 0_u32..=32,
        extra in 1_u64..=16,
    ) {
        let total = u64::from(initial).saturating_add(extra);
        let (events, report) = run_with_grants(StepDown, initial, total, &[total], seed);
        prop_assert_eq!(report.cause, TerminalCause::BudgetExhausted);
        prop_assert_eq!(report.iterations, total);
        prop_assert_eq!(
            u64::try_from(transactions(&events).len()).expect("event counts fit u64"),
            total
        );
        prop_assert!(report.best.score().is_feasible());
    }
}
