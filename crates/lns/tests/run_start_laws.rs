// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Laws of the engine-owned run-start lifecycle event.

#![allow(clippy::expect_used, reason = "law fixtures fail loudly")]

mod support;

use constraint_solver_lns::{
    AcceptancePolicy, Advance, LifecycleEvent, StoppingRule, TerminalCause, TransactionOutcome,
};

use support::{
    Countdown, PassAlways, StepDown, drive_with_grants, fixture_engine, fixture_engine_configured,
    grant,
};

#[test]
fn start_is_first_and_carries_readable_seed_authority() {
    let report = fixture_engine(StepDown, 5, 20, 4).run_to_terminal();
    let events = report.recorder().events();
    let LifecycleEvent::Start(start) = &events[0] else {
        panic!("the first lifecycle event must be the start");
    };
    assert_eq!(start.configuration, "countdown fixture");
    assert_eq!(start.initial.key, 5);
    assert_eq!(start.initial_score, Countdown::evaluate(5));
    assert_eq!(start.budget_iterations, 20);
    assert_eq!(start.run.get(), 0);
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, LifecycleEvent::Start(_)))
            .count(),
        1,
    );
}

#[test]
fn split_grants_do_not_multiply_start_or_change_events() {
    let single = fixture_engine(StepDown, 9, 30, 4).run_to_terminal();
    let split = drive_with_grants(fixture_engine(StepDown, 9, 30, 4), std::iter::repeat(1));
    assert_eq!(single.recorder().events(), split.recorder().events());
    assert_eq!(single.iterations, split.iterations);
    assert_eq!(single.rng, split.rng);
}

#[test]
fn seed_target_still_has_start_then_terminal() {
    let report = fixture_engine_configured(
        StepDown,
        0,
        10,
        4,
        StoppingRule::none().with_target(Countdown::evaluate(0)),
        AcceptancePolicy::greedy(),
    )
    .run_to_terminal();
    assert_eq!(
        report.cause,
        TerminalCause::TargetReached {
            budget_remaining: 10
        }
    );
    assert_eq!(report.iterations, 0);
    assert!(matches!(
        report.recorder().events(),
        [LifecycleEvent::Start(_), LifecycleEvent::Terminal(_)]
    ));
}

#[test]
fn abandonment_after_a_pause_keeps_one_start_and_one_terminal() {
    let Advance::Paused(paused) = fixture_engine(StepDown, 9, 20, 4).advance(grant(1)) else {
        panic!("one grant of twenty leaves the run paused");
    };
    let report = paused.finish();
    assert_eq!(
        report.cause,
        TerminalCause::Abandoned {
            budget_remaining: 19
        }
    );
    assert_eq!(
        report
            .recorder()
            .events()
            .iter()
            .filter(|event| matches!(event, LifecycleEvent::Start(_)))
            .count(),
        1,
    );
    assert_eq!(
        report
            .recorder()
            .events()
            .iter()
            .filter(|event| matches!(event, LifecycleEvent::Terminal(_)))
            .count(),
        1,
    );
}

#[test]
fn pass_only_run_has_dense_transactions_between_start_and_terminal() {
    let report = fixture_engine(PassAlways, 3, 5, 4).run_to_terminal();
    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert!(matches!(
        report.recorder().events().first(),
        Some(LifecycleEvent::Start(_))
    ));
    assert!(matches!(
        report.recorder().events().last(),
        Some(LifecycleEvent::Terminal(_))
    ));
    let Some(LifecycleEvent::Terminal(terminal)) = report.recorder().events().last() else {
        panic!("terminal event must be last");
    };
    assert_eq!(terminal.rng, report.rng);
    let transactions: Vec<_> = report
        .recorder()
        .events()
        .iter()
        .filter_map(|event| match event {
            LifecycleEvent::Transaction(transaction) => Some(transaction.as_ref()),
            LifecycleEvent::Start(_) | LifecycleEvent::Terminal(_) => None,
        })
        .collect();
    assert_eq!(transactions.len(), 5);
    for (index, transaction) in transactions.iter().enumerate() {
        assert_eq!(
            transaction.transaction.get(),
            u64::try_from(index).expect("fixture event count fits u64")
        );
        assert!(matches!(transaction.outcome, TransactionOutcome::Passed(_)));
    }
}

#[test]
fn caller_run_sequence_mints_distinct_run_ordinals() {
    let mut runs = constraint_solver_lns::RunSequence::new();
    let first = runs.start_run("first");
    let second = runs.start_run("second");
    assert_eq!(first.ordinal().get(), 0);
    assert_eq!(second.ordinal().get(), 1);
    assert_ne!(first.ordinal(), second.ordinal());
}
