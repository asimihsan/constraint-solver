// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Laws for declared-facade event retention.

#![allow(
    clippy::expect_used,
    reason = "law fixtures fail loudly when their own values are invalid"
)]

use constraint_solver_lns::{
    InvalidRetentionCapacity, IterationGrant, RetentionCapacity, RetentionPolicy, RunSequence,
};
use constraint_solver_lns_config::{DeclaredAdvance, solve_declared};

mod support;
use support::six_queens;

fn run(
    retention: Option<RetentionPolicy>,
) -> constraint_solver_lns_config::DeclaredTerminalResult<u8> {
    let config = support::base_search_config();
    let mut runs = RunSequence::default();
    solve_declared()
        .config(config)
        .problem(six_queens())
        .maybe_retention(retention)
        .rng(&constraint_solver_lns::DeterministicRng::new(17))
        .runs(&mut runs)
        .call()
        .expect("the fixed destroy schedule binds to six queens")
        .run_to_terminal()
}

#[test]
fn summary_is_default_constant_space_retention() {
    let result = run(None);
    let summary = result.recorder().summary();

    assert_eq!(result.recorder().policy(), RetentionPolicy::Summary);
    assert_eq!(summary.retained, 0);
    assert_eq!(summary.omitted, summary.observed);
    assert_eq!(result.recorder().events(), []);
    assert!(
        summary.observed >= 2,
        "start and terminal events are observed"
    );
    assert_eq!(result.iterations, 200);
    assert_eq!(result.rng.seed, 17);
}

#[test]
fn bounded_ring_wraparound_keeps_the_newest_full_retention_suffix_in_order() {
    let capacity = RetentionCapacity::try_from(2).expect("positive capacity");
    let bounded = run(Some(RetentionPolicy::Bounded(capacity)));
    let full = run(Some(RetentionPolicy::Full));
    let full_events = full.recorder().events();
    let expected = &full_events[full_events.len() - 2..];

    assert_eq!(
        bounded.recorder().policy(),
        RetentionPolicy::Bounded(capacity)
    );
    assert_eq!(bounded.recorder().events(), expected);
    assert!(
        bounded.recorder().summary().observed > 4,
        "the run must wrap around the bounded ring more than once"
    );
    assert_eq!(bounded.recorder().summary().retained, 2);
    assert_eq!(
        bounded.recorder().summary().omitted,
        bounded.recorder().summary().observed - 2
    );
    assert!(matches!(
        bounded.recorder().events().last(),
        Some(constraint_solver_lns::LifecycleEvent::Terminal(_))
    ));
}

#[test]
fn full_retention_is_repeatable_and_complete() {
    let left = run(Some(RetentionPolicy::Full));
    let right = run(Some(RetentionPolicy::Full));

    assert_eq!(left.recorder().policy(), RetentionPolicy::Full);
    assert_eq!(left.recorder().summary().omitted, 0);
    assert_eq!(
        left.recorder().summary().retained,
        left.recorder().summary().observed
    );
    assert_eq!(left.recorder().events(), right.recorder().events());
}

#[test]
fn bounded_retention_and_omission_accounting_survive_pause_and_resume() {
    let capacity = RetentionCapacity::try_from(2).expect("positive capacity");
    let mut config = support::base_search_config();
    config.budget_iterations = std::num::NonZeroU64::new(3).expect("positive budget");
    let mut runs = RunSequence::default();
    let run = solve_declared()
        .config(config)
        .problem(six_queens())
        .retention(RetentionPolicy::Bounded(capacity))
        .rng(&constraint_solver_lns::DeterministicRng::new(17))
        .runs(&mut runs)
        .call()
        .expect("the fixed destroy schedule binds to six queens");

    let DeclaredAdvance::Paused(paused) = run.advance(IterationGrant::iterations(
        std::num::NonZeroU64::new(1).expect("positive grant"),
    )) else {
        panic!("one grant must pause before the three-iteration budget is exhausted");
    };
    let before_resume = paused.recorder().summary();
    assert_eq!(before_resume.observed, 2, "start plus one transaction");
    assert_eq!(before_resume.retained, 2);
    assert_eq!(before_resume.omitted, 0);

    let result = paused.run_to_terminal();
    let after_resume = result.recorder().summary();
    assert_eq!(result.iterations, 3);
    assert_eq!(
        after_resume.observed, 5,
        "start, three transactions, terminal"
    );
    assert_eq!(after_resume.retained, 2);
    assert_eq!(after_resume.omitted, 3);
    assert_eq!(
        after_resume.retained + after_resume.omitted,
        after_resume.observed
    );
    assert!(matches!(
        result.recorder().events().last(),
        Some(constraint_solver_lns::LifecycleEvent::Terminal(_))
    ));
}

#[test]
fn zero_capacity_is_rejected_before_recording() {
    assert_eq!(
        RetentionCapacity::try_from(0),
        Err(InvalidRetentionCapacity::Zero)
    );
}
