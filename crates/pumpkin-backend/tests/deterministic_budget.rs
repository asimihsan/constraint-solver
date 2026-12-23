// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic Pumpkin search-cycle budget proofs.

use std::{
    num::{NonZeroU64, NonZeroUsize},
    time::Duration,
};

use constraint_solver_core::{
    BackendEvidence, CandidateConflict, CandidateCost, CandidateRef, CandidateSelectionCandidate,
    CandidateSelectionItem, CandidateSelectionPoolStatus, CandidateSelectionProblem, CpSolveBudget,
    SolveBudgetScope,
};
use constraint_solver_pumpkin_backend::PumpkinCandidateSelectionBackend;

#[path = "support/candidate_request.rs"]
mod candidate_request;
use candidate_request::pool_report as solve_pool;

fn candidate(id: &str) -> CandidateSelectionCandidate {
    CandidateSelectionCandidate::new(id)
}

fn reference(item: &str, candidate: &str) -> CandidateRef {
    CandidateRef::new(item, candidate)
}

fn deterministic_pool_problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("deterministic-pool")
        .with_item(CandidateSelectionItem::new(
            "route:a",
            vec![candidate("path:upper"), candidate("path:lower")],
        ))
        .with_item(CandidateSelectionItem::new(
            "route:b",
            vec![candidate("path:upper"), candidate("path:lower")],
        ))
        .with_cost(CandidateCost::new(
            reference("route:a", "path:lower"),
            "a-lower",
            1,
            1,
            "prefer upper for a",
        ))
        .with_cost(CandidateCost::new(
            reference("route:b", "path:lower"),
            "b-lower",
            1,
            2,
            "prefer upper for b",
        ))
}

fn coupled_two_solution_problem() -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new("coupled-two-solutions");
    for item_id in ["a", "b", "c"] {
        problem = problem.with_item(CandidateSelectionItem::new(
            item_id,
            vec![candidate("upper"), candidate("lower")],
        ));
    }
    for (left, right) in [("a", "b"), ("a", "c"), ("b", "c")] {
        problem = problem
            .with_conflict(CandidateConflict::new(
                CandidateRef::new(left, "upper"),
                CandidateRef::new(right, "lower"),
            ))
            .with_conflict(CandidateConflict::new(
                CandidateRef::new(left, "lower"),
                CandidateRef::new(right, "upper"),
            ));
    }
    problem
}

#[test]
fn search_cycle_limited_pool_is_reproducible() {
    let problem = deterministic_pool_problem();
    let budget = CpSolveBudget::search_cycle_limit(NonZeroU64::new(10_000).expect("non-zero"));
    let pool_size = NonZeroUsize::new(3).expect("three is non-zero");
    let expected = solve_pool(
        &PumpkinCandidateSelectionBackend,
        &problem,
        budget,
        pool_size,
    );
    let expected_projection = serde_json::to_vec(&expected.deterministic_projection())
        .expect("deterministic projection should serialize");
    assert_eq!(
        serde_json::to_string_pretty(&expected.deterministic_projection())
            .expect("deterministic projection should serialize"),
        include_str!("fixtures/deterministic_pool_projection.json").trim(),
        "the version-scoped canonical projection should match every build profile"
    );
    assert_eq!(
        expected.pool_status(),
        CandidateSelectionPoolStatus::Truncated
    );
    assert_eq!(expected.returned_count(), 3);
    assert_eq!(
        expected.observed_count(),
        4,
        "pool performs a real K+1 probe"
    );
    assert_eq!(
        expected.pool_metrics().map(|metrics| metrics.solve_count),
        Some(12),
        "four pool slots should each count semantic plus two canonical subsolves"
    );
    assert!(
        expected
            .evidence()
            .contains(&BackendEvidence::SolveBudget { budget }),
        "canonical evidence should identify the per-subsolve search-cycle budget"
    );
    assert!(
        expected
            .evidence()
            .contains(&BackendEvidence::SolveBudgetScope {
                scope: SolveBudgetScope::PerSubsolve,
            }),
        "canonical evidence should identify the per-subsolve budget scope"
    );

    for _ in 0_u8..8 {
        let actual = solve_pool(
            &PumpkinCandidateSelectionBackend,
            &problem,
            budget,
            pool_size,
        );
        assert_eq!(
            serde_json::to_vec(&actual.deterministic_projection())
                .expect("deterministic projection should serialize"),
            expected_projection
        );
    }
}

#[test]
fn search_cycle_pool_boundaries_preserve_budget_scope() {
    let budget = CpSolveBudget::search_cycle_limit(NonZeroU64::new(10_000).expect("non-zero"));
    let problem = coupled_two_solution_problem();

    let single = solve_pool(
        &PumpkinCandidateSelectionBackend,
        &problem,
        budget,
        NonZeroUsize::MIN,
    );
    assert_eq!(single.requested_count(), 1);
    assert_eq!(single.returned_count(), 1);
    assert!(
        single
            .evidence()
            .contains(&BackendEvidence::SolveBudget { budget })
    );

    let exhausted = solve_pool(
        &PumpkinCandidateSelectionBackend,
        &problem,
        budget,
        NonZeroUsize::new(3).expect("non-zero"),
    );
    assert_eq!(
        exhausted.pool_status(),
        CandidateSelectionPoolStatus::Exhausted,
        "unexpected bounded pool report: {exhausted:#?}"
    );
    assert_eq!(exhausted.returned_count(), 2);
    assert_eq!(exhausted.observed_count(), 2);
    assert_eq!(
        exhausted.pool_metrics().map(|metrics| metrics.solve_count),
        Some(7),
        "two three-level canonical solves should be followed by one infeasible rank solve"
    );
    assert_eq!(
        exhausted
            .pool_metrics()
            .map(|metrics| metrics.exclusion_post_count),
        Some(3),
        "fresh sessions replay zero, one, then two exclusions"
    );
}

#[test]
fn time_budget_evidence_retains_whole_request_scope() {
    let budget = CpSolveBudget::time_limit(Duration::from_secs(1));
    let report = solve_pool(
        &PumpkinCandidateSelectionBackend,
        &deterministic_pool_problem(),
        budget,
        NonZeroUsize::new(2).expect("non-zero"),
    );
    assert!(
        report
            .evidence()
            .contains(&BackendEvidence::SolveBudgetScope {
                scope: SolveBudgetScope::WholeRequest,
            }),
        "time-budget pool evidence should describe its request-wide deadline"
    );
}

#[test]
fn zero_time_budget_reports_zero_observed_solutions() {
    let report = solve_pool(
        &PumpkinCandidateSelectionBackend,
        &deterministic_pool_problem(),
        CpSolveBudget::time_limit(Duration::ZERO),
        NonZeroUsize::new(2).expect("two is non-zero"),
    );
    assert_eq!(report.observed_count(), 0);
    assert_eq!(report.returned_count(), 0);
}
