// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws of the declared layer and its min-conflicts search, named after
//! the five lines of the MIN-CONFLICTS pseudocode (*AIMA* 4th ed., §5.4),
//! each with a negative control.
//!
//! Fixtures are held-out-safe: a chain of not-equal constraints and a
//! small all-different — graph coloring stays untouched as the
//! post-freeze change-surface proof and must not appear here.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_lns::{
    ConflictedK, CspProblem, DestroyActionProblem, DestroySchedule, DestroySize, DeterministicRng,
    Evaluation as _, EvaluationContext, LegalMenu as _, MinConflictsRepair, MinConflictsWorkspace,
    Problem, RandomK, Repair, RepairResult, ReproducibleRng as _, RunSetupEvaluation,
    TerminalCause, VariableId,
};

mod support;
use support::solve_declared_for_tests;

#[path = "declared_laws/declaration_contracts.rs"]
mod declaration_contracts;
#[path = "declared_laws/work.rs"]
mod work;
use work::phase_work_budget;

fn budget(iterations: u64) -> NonZeroU64 {
    NonZeroU64::new(iterations).expect("test budgets are non-zero")
}

fn destroy_size(elements: usize) -> DestroySize {
    DestroySize::new(NonZeroUsize::new(elements).expect("test destroy sizes are non-zero"))
}

fn repair_once<P, R>(
    repair: &R,
    problem: &P,
    current: &constraint_solver_lns::EvaluatedState<P>,
    destroy: DestroySize,
    rng: &mut DeterministicRng,
) -> RepairResult<P>
where
    P: DestroyActionProblem,
    R: Repair<P>,
{
    let mut workspace = R::new_workspace(repair);
    let menu = problem.legal_menu(current);
    let action = (0..menu.len())
        .filter_map(|position| menu.action(position))
        .find(|action| problem.destroy_size(action) == destroy)
        .expect("the declared menu contains every legal destroy size");
    let requested = problem.requested_scope(action);
    repair.repair(
        constraint_solver_lns::RepairContext {
            problem,
            current,
            destroy,
            requested: &requested,
            rng,
        },
        &mut workspace,
    )
}

fn evaluate<P: Problem>(problem: &P, state: &P::State) -> P::Evaluation {
    problem
        .evaluate_with_work(state, EvaluationContext::RunSetup)
        .0
}

/// `length` variables over `0..values`, adjacent variables constrained to
/// differ — satisfiable whenever `values >= 2`.
fn chain_not_equal(length: u32, values: u8) -> CspProblem<u8> {
    let mut problem = CspProblem::new();
    let ids = problem.variables(length, (0..values).collect());
    for pair in ids.windows(2) {
        problem.constraint(
            pair.to_vec(),
            |scope| matches!(scope, [left, right] if left != right),
        );
    }
    problem
}

#[test]
fn declared_conflicts_are_exactly_the_failing_tests() {
    // [0, 0, 1, 1]: the chain violates (0,1) and (2,3); the conflicts
    // carry exactly those scopes, and the derived score counts them.
    let problem = chain_not_equal(4, 3);
    let evaluation = evaluate(&problem, &vec![0, 0, 1, 1]);
    let scopes: Vec<&[VariableId]> = evaluation
        .conflicts()
        .conflicts()
        .iter()
        .map(constraint_solver_lns::Conflict::scope)
        .collect();
    assert_eq!(
        scopes,
        vec![
            &[VariableId(0), VariableId(1)][..],
            &[VariableId(2), VariableId(3)][..],
        ],
    );
    assert_eq!(evaluation.score().violations().get(), 2);

    // A solution has no conflicts.
    let solved = evaluate(&problem, &vec![0, 1, 0, 1]);
    assert!(solved.conflicts().is_empty());
}

#[test]
fn minimizes_conflicts_for_the_freed_variable() {
    // A single variable under two unary constraints with exactly one
    // zero-conflict value: the repair must land on it, from every start
    // and every seed. This pins the argmin against a full-evaluation
    // ground truth (a broken incident index or an inverted ranking
    // cannot reach the unique optimum).
    let mut problem = CspProblem::new();
    let ids = problem.variables(1, vec![0_u8, 1, 2, 3]);
    problem.constraint(
        vec![ids[0]],
        |scope| matches!(scope, [value] if *value == 2),
    );
    problem.constraint(
        vec![ids[0]],
        |scope| matches!(scope, [value] if *value != 1),
    );

    for start in 0_u8..4 {
        for seed in 0..8_u64 {
            let setup = RunSetupEvaluation::evaluate(&problem, vec![start]);
            let current = setup.evaluated();
            let mut rng = DeterministicRng::new(seed).fork("minimize-law");
            let proposal = repair_once(
                &MinConflictsRepair::new(RandomK),
                &problem,
                current,
                destroy_size(1),
                &mut rng,
            );
            let RepairResult::Candidate { materialized, .. } = proposal else {
                panic!("random-k on a populated problem always proposes");
            };
            assert_eq!(
                materialized.state,
                vec![2],
                "start {start}, seed {seed}: the unique zero-conflict value must win",
            );
        }
    }
}

#[test]
fn tie_breaks_are_uniformly_drawn_not_positional() {
    // Two zero-conflict values: across seeds both must be chosen at
    // least once — the pseudocode's "randomly chosen from the minima",
    // and the negative control against a first-minimum implementation.
    let mut problem = CspProblem::new();
    let ids = problem.variables(1, vec![0_u8, 1, 2]);
    problem.constraint(
        vec![ids[0]],
        |scope| matches!(scope, [value] if *value != 0),
    );

    let mut chose = [false; 3];
    for seed in 0..32_u64 {
        let setup = RunSetupEvaluation::evaluate(&problem, vec![0]);
        let current = setup.evaluated();
        let mut rng = DeterministicRng::new(seed).fork("tie-law");
        let RepairResult::Candidate { materialized, .. } = repair_once(
            &MinConflictsRepair::new(RandomK),
            &problem,
            current,
            destroy_size(1),
            &mut rng,
        ) else {
            panic!("random-k on a populated problem always proposes");
        };
        chose[usize::from(materialized.state[0])] = true;
    }
    assert!(!chose[0], "the conflicted value must never be chosen");
    assert!(
        chose[1] && chose[2],
        "both minima must appear across seeds; a positional tie-break would pick one forever",
    );
}

#[test]
fn selects_only_conflicted_variables() {
    // Conflicted-k may only change variables that were in conflict; the
    // negative control shows random-k lacks the property, so the law is
    // not vacuous.
    let problem = chain_not_equal(8, 3);
    let mut conflicted_only = true;
    let mut random_touched_unconflicted = false;
    for seed in 0..32_u64 {
        let mut rng = DeterministicRng::new(seed).fork("selects-law");
        let start = problem.random_assignment(&mut rng);
        let setup = RunSetupEvaluation::evaluate(&problem, start.clone());
        let current = setup.evaluated();
        let conflicted: Vec<usize> = current
            .evaluation()
            .conflicts()
            .variables_in_conflict()
            .map(|variable| usize::try_from(variable.0).expect("fits"))
            .collect();

        let check = |proposal: RepairResult<CspProblem<u8>>, changed_must_be_conflicted: bool| {
            let RepairResult::Candidate { materialized, .. } = proposal else {
                return true;
            };
            let next = materialized.state;
            let all_conflicted = next
                .iter()
                .zip(&start)
                .enumerate()
                .filter(|(_slot, (after, before))| after != before)
                .all(|(slot, _values)| conflicted.contains(&slot));
            if changed_must_be_conflicted {
                all_conflicted
            } else {
                !all_conflicted
            }
        };
        let conflicted_proposal = repair_once(
            &MinConflictsRepair::new(ConflictedK),
            &problem,
            current,
            destroy_size(3),
            &mut rng.fork("conflicted"),
        );
        conflicted_only &= check(conflicted_proposal, true);

        let random_proposal = repair_once(
            &MinConflictsRepair::new(RandomK),
            &problem,
            current,
            destroy_size(3),
            &mut rng.fork("random"),
        );
        random_touched_unconflicted |= check(random_proposal, false);
    }
    assert!(
        conflicted_only,
        "conflicted-k must never change an unconflicted variable",
    );
    assert!(
        random_touched_unconflicted,
        "negative control: random-k must sometimes change an unconflicted variable",
    );
}

#[test]
fn the_assignment_stays_complete() {
    // Every repair returns a total assignment: same length, every value
    // drawn from its variable's declared domain.
    let problem = chain_not_equal(6, 2);
    for seed in 0..16_u64 {
        let mut rng = DeterministicRng::new(seed).fork("complete-law");
        let start = problem.random_assignment(&mut rng);
        let setup = RunSetupEvaluation::evaluate(&problem, start);
        let current = setup.evaluated();
        let proposal = repair_once(
            &MinConflictsRepair::new(RandomK),
            &problem,
            current,
            destroy_size(4),
            &mut rng,
        );
        let RepairResult::Candidate { materialized, .. } = proposal else {
            panic!("random-k on a populated problem always proposes");
        };
        let next = materialized.state;
        assert_eq!(next.len(), 6);
        for (slot, value) in next.iter().enumerate() {
            let variable = VariableId(u32::try_from(slot).expect("fits"));
            assert!(
                problem.domain(variable).contains(value),
                "seed {seed}: slot {slot} left its domain",
            );
        }
    }
}

#[test]
fn returns_on_solution_before_spending() {
    // A problem whose constraints always hold: the random initial
    // assignment is already a solution, so the solve entry ends
    // TargetReached with zero iterations and retains no event stream through
    // its default no-op recorder.
    let mut problem = CspProblem::new();
    let ids = problem.variables(4, vec![0_u8, 1]);
    problem.constraint(ids, |_scope| true);
    let phase_work_budget = phase_work_budget(&problem, 100);

    let report = solve_declared_for_tests()
        .configuration("returns-on-solution law")
        .problem(problem)
        .selector(ConflictedK)
        .destroy(DestroySchedule::fixed(destroy_size(2)))
        .budget(budget(100))
        .phase_work_budget(phase_work_budget)
        .maybe_stagnation(None)
        .maybe_probe_meter(None)
        .maybe_acceptance(None)
        .recorder(constraint_solver_lns::NoopRecorder)
        .rng(&DeterministicRng::new(1))
        .call();
    assert_eq!(
        report.cause,
        TerminalCause::TargetReached {
            budget_remaining: 100
        },
    );
    assert_eq!(report.iterations, 0);
    assert_eq!(std::mem::size_of_val(report.recorder()), 0);
}

#[test]
fn conflicted_k_reports_executed_realization_failure_on_a_feasible_state() {
    // Direct repair call on a conflict-free state: nothing to free, a
    // typed executed realization failure — never unavailability and never a
    // fabricated move. The lifecycle may later classify this as a pass.
    let problem = chain_not_equal(4, 3);
    let setup = RunSetupEvaluation::evaluate(&problem, vec![0, 1, 0, 1]);
    let current = setup.evaluated();
    let mut rng = DeterministicRng::new(2).fork("realization-failure-law");
    let proposal = repair_once(
        &MinConflictsRepair::new(ConflictedK),
        &problem,
        current,
        destroy_size(2),
        &mut rng,
    );
    assert!(matches!(proposal, RepairResult::RealizationFailed { .. }));
}

#[test]
fn an_empty_declaration_reports_realization_failure_when_called_directly() {
    let problem: CspProblem<u8> = CspProblem::new();
    let setup = RunSetupEvaluation::evaluate(&problem, Vec::new());
    let current = setup.evaluated();
    let mut rng = DeterministicRng::new(3).fork("empty-law");
    let repair = MinConflictsRepair::new(RandomK);
    let mut workspace: MinConflictsWorkspace<(), u8> =
        <MinConflictsRepair<RandomK> as Repair<CspProblem<u8>>>::new_workspace(&repair);
    let requested =
        constraint_solver_lns::OrderedValues::singleton(constraint_solver_lns::DeclaredAction {
            destroy: destroy_size(1),
        });
    let proposal = repair.repair(
        constraint_solver_lns::RepairContext {
            problem: &problem,
            current,
            destroy: destroy_size(1),
            requested: &requested,
            rng: &mut rng,
        },
        &mut workspace,
    );
    assert!(matches!(proposal, RepairResult::RealizationFailed { .. }));
}

#[test]
fn exhausts_budget_deterministically() {
    // A chain with one always-false constraint welded on: never solvable
    // (the floor is one violation). The default solve facade uses the
    // constant-space no-op recorder, so this law pins terminal replay while
    // the generic LNS operator laws separately pin seed-sensitive streams.
    let unsatisfiable = || {
        let mut problem = chain_not_equal(4, 2);
        problem.constraint(vec![VariableId(0)], |_scope| false);
        problem
    };
    let run = |seed: u64| {
        let problem = unsatisfiable();
        let phase_work_budget = phase_work_budget(&problem, 40);
        solve_declared_for_tests()
            .configuration("deterministic exhaustion law")
            .problem(problem)
            .selector(ConflictedK)
            .destroy(DestroySchedule::fixed(destroy_size(1)))
            .budget(budget(40))
            .phase_work_budget(phase_work_budget)
            .maybe_stagnation(None)
            .maybe_probe_meter(None)
            .maybe_acceptance(None)
            .recorder(constraint_solver_lns::NoopRecorder)
            .rng(&DeterministicRng::new(seed))
            .call()
    };
    let report_a = run(4);
    let report_b = run(4);
    assert_eq!(report_a.cause, TerminalCause::BudgetExhausted);
    assert_eq!(report_a.iterations, 40);
    assert_eq!(report_a.best.state(), report_b.best.state());
    assert_eq!(report_a.current.state(), report_b.current.state());
    assert_eq!(report_a.rng, report_b.rng);
    assert_eq!(report_a.best.score().violations().get(), 1);
}

#[test]
fn the_solver_solves_a_satisfiable_chain() {
    // End to end on a pinned seed: a satisfiable chain reaches a
    // solution within budget, ending TargetReached with the solution's
    // conflicts empty.
    let problem = chain_not_equal(12, 3);
    let phase_work_budget = phase_work_budget(&problem, 2_000);
    let report = solve_declared_for_tests()
        .configuration("satisfiable chain law")
        .problem(problem)
        .selector(ConflictedK)
        .destroy(DestroySchedule::fixed(destroy_size(2)))
        .budget(budget(2_000))
        .phase_work_budget(phase_work_budget)
        .maybe_stagnation(None)
        .maybe_probe_meter(None)
        .maybe_acceptance(None)
        .recorder(constraint_solver_lns::NoopRecorder)
        .rng(&DeterministicRng::new(6))
        .call();
    assert!(
        matches!(report.cause, TerminalCause::TargetReached { .. }),
        "a 12-variable 3-value chain must solve within 2000 iterations",
    );
    assert!(report.best.evaluation().conflicts().is_empty());
    assert!(report.iterations < 2_000);
}

#[test]
fn the_solver_solves_with_random_destroys() {
    // The solve entry end-to-end with the random-k destroy: every other
    // solve-entry law drives conflicted-k, which would leave the
    // random-k arm exercised only through direct repair calls.
    let problem = chain_not_equal(8, 3);
    let phase_work_budget = phase_work_budget(&problem, 2_000);
    let report = solve_declared_for_tests()
        .configuration("random destroy law")
        .problem(problem)
        .selector(RandomK)
        .destroy(DestroySchedule::fixed(destroy_size(2)))
        .budget(budget(2_000))
        .phase_work_budget(phase_work_budget)
        .maybe_stagnation(None)
        .maybe_probe_meter(None)
        .maybe_acceptance(None)
        .recorder(constraint_solver_lns::NoopRecorder)
        .rng(&DeterministicRng::new(7))
        .call();
    assert!(
        matches!(report.cause, TerminalCause::TargetReached { .. }),
        "an 8-variable 3-value chain must solve under random-k destroys",
    );
}
