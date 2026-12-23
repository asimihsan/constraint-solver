// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Typed early-stopping laws over the v2 lifecycle.

#![allow(clippy::expect_used, reason = "law fixtures fail loudly")]

mod support;

use std::num::NonZeroU64;

use constraint_solver_lns::{
    AcceptancePolicy, FeasibilityFirstScore, LifecycleEvent, NoQuality, StoppingRule,
    TerminalCause, TransactionOutcome, ViolationCount,
};

use support::{
    PassAlways, ProposeCurrent, RandomStep, StepDown, drive_with_grants, fixture_engine_configured,
};

fn target(bound: u32) -> StoppingRule<NoQuality> {
    StoppingRule::none().with_target(FeasibilityFirstScore::new(
        ViolationCount::new(bound),
        NoQuality,
    ))
}

fn stagnation(bound: u64) -> StoppingRule<NoQuality> {
    StoppingRule::none().with_stagnation(NonZeroU64::new(bound).expect("nonzero bound"))
}

fn run<F: support::FixtureProposer>(
    fixture: F,
    initial: u32,
    budget: u64,
    seed: u64,
    stopping: StoppingRule<NoQuality>,
) -> support::CountdownReport<F::Policy> {
    fixture_engine_configured(
        fixture,
        initial,
        budget,
        seed,
        stopping,
        AcceptancePolicy::greedy(),
    )
    .run_to_terminal()
}

#[test]
fn target_preserves_unspent_budget_and_checks_the_seed() {
    let reached = run(StepDown, 10, 50, 1, target(5));
    assert_eq!(
        reached.cause,
        TerminalCause::TargetReached {
            budget_remaining: 45
        }
    );
    assert_eq!(reached.iterations, 5);

    let seed = run(StepDown, 5, 50, 1, target(5));
    assert_eq!(
        seed.cause,
        TerminalCause::TargetReached {
            budget_remaining: 50
        }
    );
    assert_eq!(seed.iterations, 0);
    assert!(matches!(
        seed.recorder().events(),
        [LifecycleEvent::Start(_), LifecycleEvent::Terminal(_)]
    ));
}

#[test]
fn feasibility_has_a_distinct_cause_and_precedes_an_exact_score_target() {
    let both = target(0).with_feasibility_target();
    let report = run(StepDown, 0, 50, 1, both);

    assert_eq!(
        report.cause,
        TerminalCause::FeasibilityReached {
            budget_remaining: 50
        }
    );
    assert_eq!(report.iterations, 0);
}

#[test]
fn stagnation_counts_rejections_and_passes() {
    let rejected = run(ProposeCurrent, 9, 50, 2, stagnation(7));
    assert_eq!(
        rejected.cause,
        TerminalCause::Stagnated {
            budget_remaining: 43,
            since_best: 7
        }
    );
    let passed = run(PassAlways, 9, 50, 3, stagnation(4));
    assert_eq!(
        passed.cause,
        TerminalCause::Stagnated {
            budget_remaining: 46,
            since_best: 4
        }
    );
    assert!(
        passed
            .recorder()
            .events()
            .iter()
            .filter_map(|event| match event {
                LifecycleEvent::Transaction(transaction) => Some(transaction.as_ref()),
                LifecycleEvent::Start(_) | LifecycleEvent::Terminal(_) => None,
            })
            .all(|transaction| matches!(transaction.outcome, TransactionOutcome::Passed(_)))
    );
}

#[test]
fn promotions_reset_stagnation() {
    let report = run(StepDown, 30, 10, 4, stagnation(1));
    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(report.iterations, 10);
}

#[test]
fn stopping_wins_on_the_last_budgeted_iteration() {
    let target_report = run(StepDown, 5, 5, 5, target(0));
    assert_eq!(
        target_report.cause,
        TerminalCause::TargetReached {
            budget_remaining: 0
        }
    );
    let stagnated = run(ProposeCurrent, 9, 6, 11, stagnation(6));
    assert_eq!(
        stagnated.cause,
        TerminalCause::Stagnated {
            budget_remaining: 0,
            since_best: 6
        }
    );
}

#[test]
fn unmet_target_falls_through_to_stagnation() {
    let rule = target(0).with_stagnation(NonZeroU64::new(5).expect("nonzero bound"));
    let report = run(ProposeCurrent, 9, 50, 10, rule);
    assert_eq!(
        report.cause,
        TerminalCause::Stagnated {
            budget_remaining: 45,
            since_best: 5
        }
    );
}

#[test]
fn stopping_changes_only_the_terminal_prefix_length() {
    let full = run(RandomStep, 20, 200, 7, StoppingRule::none());
    let stopped = run(RandomStep, 20, 200, 7, stagnation(10));
    assert_eq!(full.cause, TerminalCause::BudgetExhausted);
    assert!(matches!(stopped.cause, TerminalCause::Stagnated { .. }));
    let prefix = stopped.recorder().events().len().saturating_sub(1);
    assert_eq!(
        &stopped.recorder().events()[..prefix],
        &full.recorder().events()[..prefix]
    );
}

#[test]
fn stopped_endings_replay_across_grant_splits() {
    let single = run(RandomStep, 20, 100, 8, stagnation(6));
    let split = drive_with_grants(
        fixture_engine_configured(
            RandomStep,
            20,
            100,
            8,
            stagnation(6),
            AcceptancePolicy::greedy(),
        ),
        std::iter::repeat(1),
    );
    assert_eq!(single.recorder().events(), split.recorder().events());
    assert_eq!(single.cause, split.cause);
    assert_eq!(single.rng, split.rng);
}
