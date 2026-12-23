// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(missing_docs, reason = "integration test module has no public API")]
#![allow(
    clippy::expect_used,
    clippy::wildcard_enum_match_arm,
    reason = "test helpers extract one evidence variant and assert required setup"
)]
#![cfg(not(target_arch = "wasm32"))]

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_conflict_graph_backend::ConflictGraphCandidateSelectionBackend;
use constraint_solver_model::{
    BackendEvidence, BudgetKind, CandidateCost, CandidateSelectionBackend as _,
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionPoolPolicy,
    CandidateSelectionPoolStatus, CandidateSelectionProblem, CandidateSelectionStatus,
    CpSolveBudget, FeatureKey, SolveBudgetScope,
};

#[path = "support/mod.rs"]
mod request_support;

fn independent(count: usize) -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("independent").with_items((0..count).map(|item| {
        CandidateSelectionItem::new(
            format!("i{item}"),
            ["c0", "c1"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        )
    }))
}

fn scored_independent() -> CandidateSelectionProblem {
    independent(2).with_cost(CandidateCost::new(
        constraint_solver_model::CandidateRef::new("i0", "c1"),
        FeatureKey::from("i0-c1"),
        1,
        1,
        "fixture unary",
    ))
}

#[test]
fn observed_solutions_counts_distinct_assignments_across_pool_cutoffs() {
    for (requested, expected_status) in [
        (1, CandidateSelectionPoolStatus::SingleCandidate),
        (2, CandidateSelectionPoolStatus::Truncated),
        (3, CandidateSelectionPoolStatus::Truncated),
        (4, CandidateSelectionPoolStatus::Exhausted),
    ] {
        let report = pool(&scored_independent(), CpSolveBudget::Unbounded, requested);
        assert_eq!(report.observed_count(), 4);
        assert_eq!(report.pool_status(), expected_status);
        assert_eq!(report.returned_count(), requested.min(4));
    }
}

#[test]
fn assignment_coverage_policy_reaches_a_late_tied_choice() {
    let canonical = pool(&independent(2), CpSolveBudget::Unbounded, 2);
    let covered = request_support::solve_pool_with_policy(
        &ConflictGraphCandidateSelectionBackend,
        &independent(2),
        CpSolveBudget::Unbounded,
        NonZeroUsize::new(2).expect("two"),
        CandidateSelectionPoolPolicy::AssignmentCoverage,
    );
    let canonical_assignments = canonical
        .solutions()
        .iter()
        .map(|solution| solution.assignment.clone())
        .collect::<Vec<_>>();
    let covered_assignments = covered
        .solutions()
        .iter()
        .map(|solution| solution.assignment.clone())
        .collect::<Vec<_>>();
    assert_ne!(canonical_assignments, covered_assignments);
    assert_eq!(covered.returned_count(), 2);
    assert_eq!(covered.observed_count(), 4);
    assert!(covered_assignments.iter().any(|assignment| {
        assignment.get("i0").map(AsRef::as_ref) == Some("c1")
            && assignment.get("i1").map(AsRef::as_ref) == Some("c1")
    }));
}

fn pool(
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
    requested: usize,
) -> constraint_solver_model::CandidateSelectionPoolReport {
    request_support::solve_pool(
        &ConflictGraphCandidateSelectionBackend,
        problem,
        budget,
        NonZeroUsize::new(requested).expect("requested pool is non-zero"),
    )
}

fn work(
    report: &constraint_solver_model::CandidateSelectionPoolReport,
) -> constraint_solver_model::CandidateSelectionSearchWork {
    report
        .evidence()
        .iter()
        .find_map(|item| match item {
            BackendEvidence::CandidateSelectionSearchWork { work, .. } => Some(*work),
            _ => None,
        })
        .expect("search-work evidence")
}

#[test]
fn k_one_preserves_single_candidate_and_first_canonical_solution() {
    let report = pool(&independent(2), CpSolveBudget::Unbounded, 1);
    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        report.pool_status(),
        CandidateSelectionPoolStatus::SingleCandidate
    );
    assert_eq!(report.returned_count(), 1);
    assert_eq!(
        report.solutions()[0]
            .assignment
            .get("i0")
            .map(AsRef::as_ref),
        Some("c0")
    );
    assert_eq!(
        report.solutions()[0]
            .assignment
            .get("i1")
            .map(AsRef::as_ref),
        Some("c0")
    );
    assert!(report.evidence().iter().any(|evidence| matches!(
        evidence,
        BackendEvidence::CandidateSelectionSearchTermination {
            disposition:
                constraint_solver_model::CandidateSelectionTerminationDisposition::Terminated(
                    constraint_solver_model::CandidateSelectionSearchTermination::GoalSatisfied
                ),
            ..
        }
    )));
}

#[test]
fn capabilities_and_preflight_match_the_three_supported_budget_families() {
    let backend = ConflictGraphCandidateSelectionBackend;
    let capabilities = backend.capabilities();
    assert!(capabilities.budgets.contains(&BudgetKind::Unbounded));
    assert!(capabilities.budgets.contains(&BudgetKind::AssignmentLimit));
    assert!(capabilities.budgets.contains(&BudgetKind::SearchCycleLimit));
    assert!(!capabilities.budgets.contains(&BudgetKind::TimeLimit));
    let assignment_limited = request_support::solve(
        &backend,
        &independent(1),
        CpSolveBudget::assignment_limit(1),
    );
    assert!(!matches!(
        assignment_limited.status(),
        CandidateSelectionStatus::Unsupported { .. }
    ));
    let cycle_limited = request_support::solve(
        &backend,
        &independent(1),
        CpSolveBudget::search_cycle_limit(NonZeroU64::MIN),
    );
    assert!(!matches!(
        cycle_limited.status(),
        CandidateSelectionStatus::Unsupported { .. }
    ));
    let unsupported = request_support::solve_pool(
        &backend,
        &independent(1),
        CpSolveBudget::time_limit(std::time::Duration::from_millis(1)),
        NonZeroUsize::new(2).expect("two"),
    );
    assert!(matches!(
        unsupported.status(),
        CandidateSelectionStatus::Unsupported { .. }
    ));
    assert_eq!(
        unsupported.pool_status(),
        CandidateSelectionPoolStatus::Unsupported
    );
    assert!(unsupported.evidence().iter().any(|evidence| matches!(
        evidence,
        BackendEvidence::CandidateSelectionTerminalCause {
            cause: constraint_solver_model::CandidateSelectionTerminalCause::UnsupportedBudget {
                budget: CpSolveBudget::TimeLimit(_)
            },
            ..
        }
    )));
    assert!(unsupported.evidence().iter().any(|evidence| matches!(
        evidence,
        BackendEvidence::CandidateSelectionProblemShape { .. }
    )));
    assert!(!unsupported.evidence().iter().any(|evidence| matches!(
        evidence,
        BackendEvidence::CandidateSelectionSearchWork { .. }
    )));
    assert!(unsupported.evidence().iter().any(|evidence| matches!(
        evidence,
        BackendEvidence::AssignmentsVisitedUnavailable { .. }
    )));
}

#[test]
fn k_plus_one_proves_truncation_and_exact_k_exhaustion() {
    let problem = independent(8);
    let truncated = pool(&problem, CpSolveBudget::assignment_limit(9), 8);
    assert_eq!(truncated.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        truncated.pool_status(),
        CandidateSelectionPoolStatus::Truncated
    );
    assert_eq!(truncated.returned_count(), 8);
    assert_eq!(truncated.observed_count(), 9);
    assert_eq!(work(&truncated).completed_assignments, 9);
    assert!(truncated.evidence().iter().any(|evidence| matches!(
        evidence,
        BackendEvidence::CandidateSelectionSearchTermination {
            disposition:
                constraint_solver_model::CandidateSelectionTerminationDisposition::Terminated(
                    constraint_solver_model::CandidateSelectionSearchTermination::GoalSatisfied
                ),
            ..
        }
    )));

    let budget_stop = pool(&problem, CpSolveBudget::assignment_limit(8), 8);
    assert_eq!(budget_stop.status(), CandidateSelectionStatus::Feasible);
    assert_eq!(
        budget_stop.pool_status(),
        CandidateSelectionPoolStatus::Truncated
    );
    assert_eq!(budget_stop.observed_count(), 8);
    assert_eq!(truncated.solutions(), budget_stop.solutions());

    let exhausted = pool(&independent(1), CpSolveBudget::Unbounded, 2);
    assert_eq!(exhausted.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        exhausted.pool_status(),
        CandidateSelectionPoolStatus::Exhausted
    );
    assert_eq!(exhausted.returned_count(), 2);
    assert_eq!(exhausted.observed_count(), 2);
}

/// The next distinct visit certifies an omission and leaves the rank order intact.
#[test]
fn one_more_assignment_budget_unit_proves_the_same_canonical_prefix() {
    let problem = independent(3);
    let capacity = 3;
    let at_capacity = pool(&problem, CpSolveBudget::assignment_limit(3), capacity);
    let one_more = pool(&problem, CpSolveBudget::assignment_limit(4), capacity);
    assert_eq!(at_capacity.solutions(), one_more.solutions());
    assert_eq!(at_capacity.status(), CandidateSelectionStatus::Feasible);
    assert_eq!(at_capacity.observed_count(), capacity);
    assert!(at_capacity.evidence().iter().any(|evidence| matches!(
        evidence,
        BackendEvidence::CandidateSelectionSearchTermination {
            disposition: constraint_solver_model::CandidateSelectionTerminationDisposition::Terminated(
                constraint_solver_model::CandidateSelectionSearchTermination::AssignmentBudgetExhausted { limit }
            ),
            ..
        } if limit.get() == 3
    )));
    assert_eq!(one_more.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        one_more.pool_status(),
        CandidateSelectionPoolStatus::Truncated
    );
    assert_eq!(one_more.observed_count(), capacity + 1);
    assert_eq!(work(&one_more).completed_assignments, 4);
    assert!(one_more.evidence().iter().any(|evidence| matches!(
        evidence,
        BackendEvidence::CandidateSelectionSearchTermination {
            disposition:
                constraint_solver_model::CandidateSelectionTerminationDisposition::Terminated(
                    constraint_solver_model::CandidateSelectionSearchTermination::GoalSatisfied
                ),
            ..
        }
    )));
}

#[test]
fn assignment_limit_counts_completed_leaves_only() {
    let report = pool(&independent(2), CpSolveBudget::assignment_limit(2), 3);
    assert_eq!(report.status(), CandidateSelectionStatus::Feasible);
    assert_eq!(
        report.pool_status(),
        CandidateSelectionPoolStatus::Truncated
    );
    assert_eq!(report.returned_count(), 2);
    assert_eq!(work(&report).completed_assignments, 2);
}

#[test]
fn search_cycle_limit_allows_n_polls_and_stops_before_n_plus_one() {
    let one = pool(
        &independent(1),
        CpSolveBudget::search_cycle_limit(NonZeroU64::MIN),
        1,
    );
    assert_eq!(one.status(), CandidateSelectionStatus::Unknown);
    assert_eq!(
        work(&one).candidate_trials + work(&one).singleton_propagations,
        1
    );

    let two = pool(
        &independent(1),
        CpSolveBudget::search_cycle_limit(NonZeroU64::new(2).expect("two")),
        1,
    );
    assert_eq!(two.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        work(&two).candidate_trials + work(&two).singleton_propagations,
        2
    );
    assert!(two.evidence().contains(&BackendEvidence::SolveBudgetScope {
        scope: SolveBudgetScope::PerSubsolve,
    }));
}

#[test]
fn cycle_budget_spans_initial_propagation_decisions_and_solution_emission() {
    let singleton_then_open = CandidateSelectionProblem::new("before-decision")
        .with_item(CandidateSelectionItem::new(
            "a",
            vec![CandidateSelectionCandidate::new("c0")],
        ))
        .with_item(CandidateSelectionItem::new(
            "b",
            ["c0", "c1"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ));
    let before_decision = pool(
        &singleton_then_open,
        CpSolveBudget::search_cycle_limit(NonZeroU64::MIN),
        1,
    );
    assert_eq!(before_decision.status(), CandidateSelectionStatus::Unknown);
    assert_eq!(work(&before_decision).singleton_propagations, 1);
    assert_eq!(work(&before_decision).candidate_trials, 0);

    let across_solutions = pool(
        &independent(1),
        CpSolveBudget::search_cycle_limit(NonZeroU64::new(2).expect("two")),
        2,
    );
    assert_eq!(
        across_solutions.status(),
        CandidateSelectionStatus::Feasible
    );
    assert_eq!(
        across_solutions.pool_status(),
        CandidateSelectionPoolStatus::Truncated
    );
    assert_eq!(across_solutions.returned_count(), 1);
    assert_eq!(work(&across_solutions).completed_assignments, 1);
}

#[test]
fn cycle_budget_stops_during_branch_created_singleton_propagation() {
    let problem = CandidateSelectionProblem::new("cascade")
        .with_item(CandidateSelectionItem::new(
            "a",
            ["c0", "c1"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ))
        .with_item(CandidateSelectionItem::new(
            "b",
            ["c0", "c1"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ))
        .with_conflict(constraint_solver_model::CandidateConflict::new(
            constraint_solver_model::CandidateRef::new("a", "c0"),
            constraint_solver_model::CandidateRef::new("b", "c1"),
        ));
    let report = pool(
        &problem,
        CpSolveBudget::search_cycle_limit(NonZeroU64::new(2).expect("two")),
        1,
    );
    assert_eq!(report.status(), CandidateSelectionStatus::Unknown);
    assert_eq!(work(&report).candidate_trials, 1);
    assert_eq!(work(&report).singleton_propagations, 1);
    assert_eq!(work(&report).completed_assignments, 0);
}

#[test]
fn zero_one_exact_k_and_budget_terminal_rows_are_coherent() {
    let infeasible = CandidateSelectionProblem::new("empty-domain")
        .with_item(CandidateSelectionItem::new(
            "a",
            vec![CandidateSelectionCandidate::new("c0")],
        ))
        .with_conflict(constraint_solver_model::CandidateConflict::new(
            constraint_solver_model::CandidateRef::new("a", "c0"),
            constraint_solver_model::CandidateRef::new("a", "c0"),
        ));
    let zero = pool(&infeasible, CpSolveBudget::Unbounded, 2);
    assert_eq!(zero.status(), CandidateSelectionStatus::Infeasible);
    assert_eq!(zero.pool_status(), CandidateSelectionPoolStatus::Exhausted);
    assert_eq!(zero.returned_count(), 0);

    let exactly_one = CandidateSelectionProblem::new("one").with_item(CandidateSelectionItem::new(
        "a",
        vec![CandidateSelectionCandidate::new("c0")],
    ));
    let one = pool(&exactly_one, CpSolveBudget::Unbounded, 2);
    assert_eq!(one.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(one.pool_status(), CandidateSelectionPoolStatus::Exhausted);
    assert_eq!(one.returned_count(), 1);

    let budget_zero = pool(
        &independent(1),
        CpSolveBudget::search_cycle_limit(NonZeroU64::MIN),
        2,
    );
    assert_eq!(budget_zero.status(), CandidateSelectionStatus::Unknown);
    assert_eq!(
        budget_zero.pool_status(),
        CandidateSelectionPoolStatus::Truncated
    );
    assert_eq!(budget_zero.returned_count(), 0);
}
