// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Laws for the resumable quality-bearing declared facade.

#![allow(
    clippy::expect_used,
    reason = "law fixtures fail loudly when their own values are invalid"
)]

use constraint_solver_lns::{
    CspProblem, IterationGrant, LifecycleEvent, RetentionCapacity, RetentionPolicy, RunSequence,
    TerminalCause,
};
use constraint_solver_lns_config::{DeclaredAdvance, TerminationConfig, solve_declared};

mod support;

fn quality_problem() -> CspProblem<u8, u16> {
    let mut problem = CspProblem::new();
    problem.variables(2, vec![0, 1]);
    problem.soft_objective(|state| state.iter().map(|value| u16::from(*value)).sum())
}

#[test]
fn quality_bearing_facade_pauses_and_resumes_without_exposing_dispatch_types() {
    let mut config = support::base_search_config();
    config.budget_iterations = std::num::NonZeroU64::new(2).expect("positive budget");
    let capacity = RetentionCapacity::try_from(2).expect("positive capacity");
    let mut runs = RunSequence::new();
    let run = solve_declared()
        .config(config)
        .problem(quality_problem())
        .retention(RetentionPolicy::Bounded(capacity))
        .rng(&constraint_solver_lns::DeterministicRng::new(31))
        .runs(&mut runs)
        .call()
        .expect("the fixed schedule binds to the quality fixture");

    assert_eq!(run.configuration().termination, TerminationConfig::Budget);
    let DeclaredAdvance::Paused(paused) = run.advance(IterationGrant::iterations(
        std::num::NonZeroU64::new(1).expect("positive grant"),
    )) else {
        panic!("one grant must leave one declared iteration available");
    };
    assert_eq!(paused.iterations(), 1);
    assert_eq!(paused.recorder().summary().observed, 2);

    let terminal = paused.run_to_terminal();
    assert_eq!(terminal.iterations, 2);
    assert!(matches!(terminal.cause, TerminalCause::BudgetExhausted));
    assert_eq!(terminal.problem.variable_count(), 2);
    assert_eq!(terminal.recorder().summary().observed, 4);
}

#[test]
fn first_feasible_is_an_explicit_quality_safe_stopping_choice() {
    let mut config = support::base_search_config();
    config.termination = TerminationConfig::FirstFeasible;
    let mut runs = RunSequence::new();
    let terminal = solve_declared()
        .config(config)
        .problem(quality_problem())
        .rng(&constraint_solver_lns::DeterministicRng::new(31))
        .runs(&mut runs)
        .call()
        .expect("the fixed schedule binds to the quality fixture")
        .run_to_terminal();

    assert_eq!(terminal.iterations, 0);
    assert!(matches!(
        terminal.cause,
        TerminalCause::FeasibilityReached { .. }
    ));
}

#[test]
fn caller_owned_sequence_mints_contiguous_run_occurrences() {
    let config = support::base_search_config();
    let rng = constraint_solver_lns::DeterministicRng::new(31);
    let mut runs = RunSequence::new();

    let first = solve_declared()
        .config(config.clone())
        .problem(quality_problem())
        .rng(&rng)
        .runs(&mut runs)
        .call()
        .expect("the first run resolves")
        .finish();
    let second = solve_declared()
        .config(config)
        .problem(quality_problem())
        .rng(&rng)
        .runs(&mut runs)
        .call()
        .expect("the second run resolves")
        .finish();

    assert_eq!(first.run.get(), 0);
    assert_eq!(second.run.get(), 1);
}

#[test]
fn paused_facade_can_finish_with_exact_abandonment_evidence() {
    let mut config = support::base_search_config();
    config.budget_iterations = std::num::NonZeroU64::new(3).expect("positive budget");
    let mut runs = RunSequence::new();
    let run = solve_declared()
        .config(config)
        .problem(quality_problem())
        .retention(RetentionPolicy::Full)
        .rng(&constraint_solver_lns::DeterministicRng::new(31))
        .runs(&mut runs)
        .call()
        .expect("the fixed schedule binds to the quality fixture");
    let DeclaredAdvance::Paused(paused) = run.advance(IterationGrant::iterations(
        std::num::NonZeroU64::new(1).expect("positive grant"),
    )) else {
        panic!("one grant must leave work available");
    };

    let terminal = paused.finish();
    assert_eq!(terminal.iterations, 1);
    assert_eq!(terminal.budget_remaining, 2);
    assert_eq!(
        terminal.cause,
        TerminalCause::Abandoned {
            budget_remaining: 2
        }
    );
    assert_eq!(terminal.recorder().summary().observed, 3);
    assert!(matches!(
        terminal.recorder().events(),
        [
            LifecycleEvent::Start(_),
            LifecycleEvent::Transaction(_),
            LifecycleEvent::Terminal(_)
        ]
    ));
}
