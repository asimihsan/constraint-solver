// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Parity and phase-counter tests for the fresh-session Pumpkin solution pool.
//!
//! Canonical rank fixes are permanent constraints, so production and the
//! explicit reference both rebuild per pool slot and replay prior exclusions.

#![allow(
    clippy::expect_used,
    clippy::missing_assert_message,
    reason = "shared parity helpers assert across fixtures outside #[test] functions"
)]

use std::{num::NonZeroUsize, time::Duration};

use constraint_solver_core::{
    BackendEvidence, CandidateConflict, CandidateCost, CandidateCostSource, CandidateRef,
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionPoolReport,
    CandidateSelectionPoolStatus, CandidateSelectionProblem, CandidateSelectionSearchTermination,
    CandidateSelectionStatus, CandidateSelectionTerminationDisposition, CandidateTupleCost,
    CpSolveBudget,
};
use constraint_solver_pumpkin_backend::PumpkinCandidateSelectionBackend;

#[path = "support/candidate_request.rs"]
mod candidate_request;
use candidate_request::pool_report as solve_pool;

fn candidate(id: &str) -> CandidateSelectionCandidate {
    CandidateSelectionCandidate::new(id)
}

fn item(id: &str, candidates: Vec<CandidateSelectionCandidate>) -> CandidateSelectionItem {
    CandidateSelectionItem::new(id, candidates)
}

fn reference(item: &str, candidate: &str) -> CandidateRef {
    CandidateRef::new(item, candidate)
}

const fn pool_up_to(count: usize) -> NonZeroUsize {
    match NonZeroUsize::new(count) {
        Some(value) => value,
        None => NonZeroUsize::MIN,
    }
}

fn exact_two_solution_problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("exact-two-selection").with_item(item(
        "route:a",
        vec![candidate("path:upper"), candidate("path:lower")],
    ))
}

#[test]
fn pool_stop_distinguishes_omitted_witness_from_exact_exhaustion() {
    let problem = exact_two_solution_problem().with_item(item(
        "route:b",
        vec![candidate("path:right"), candidate("path:left")],
    ));
    for (capacity, observed, pool_status, stop) in [
        (
            2,
            3,
            CandidateSelectionPoolStatus::Truncated,
            CandidateSelectionSearchTermination::GoalSatisfied,
        ),
        (
            4,
            4,
            CandidateSelectionPoolStatus::Exhausted,
            CandidateSelectionSearchTermination::FrontierExhausted,
        ),
    ] {
        let report = solve_pool(
            &PumpkinCandidateSelectionBackend,
            &problem,
            CpSolveBudget::Unbounded,
            pool_up_to(capacity),
        );
        assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
        assert_eq!(report.returned_count(), capacity);
        assert_eq!(report.observed_count(), observed);
        assert_eq!(report.pool_status(), pool_status);
        assert!(report.evidence().contains(
            &BackendEvidence::CandidateSelectionSearchTermination {
                backend: report.backend(),
                disposition: CandidateSelectionTerminationDisposition::Terminated(stop),
            }
        ));
    }
}

fn tiny_selection_problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("tiny-selection")
        .with_item(item(
            "route:a",
            vec![candidate("path:detour"), candidate("path:direct")],
        ))
        .with_item(item(
            "route:b",
            vec![candidate("path:detour"), candidate("path:direct")],
        ))
        .with_conflict(CandidateConflict::new(
            reference("route:a", "path:direct"),
            reference("route:b", "path:direct"),
        ))
        .with_cost(CandidateCost::new(
            reference("route:a", "path:detour"),
            "preference:a:detour",
            1,
            4,
            "a detour cost",
        ))
        .with_cost(CandidateCost::new(
            reference("route:b", "path:detour"),
            "preference:b:detour",
            1,
            1,
            "b detour cost",
        ))
}

fn tuple_cost_pool_problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("tuple-cost-pool")
        .with_item(item("a", vec![candidate("left"), candidate("right")]))
        .with_item(item("b", vec![candidate("left"), candidate("right")]))
        .with_cost(CandidateCost::new(
            reference("a", "right"),
            "unary:a:right",
            1,
            -4,
            "prefer a right",
        ))
        .with_cost(CandidateCost::new(
            reference("b", "right"),
            "unary:b:right",
            1,
            -2,
            "weakly prefer b right",
        ))
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([reference("a", "right"), reference("b", "right")])
                .feature("tuple-cost:pool-positive-penalty")
                .weight(1)
                .value(8)
                .description("positive tuple penalty steers pool ranking")
                .sources([CandidateCostSource::new("fixture:pumpkin-pool")])
                .build(),
        )
}

/// Neutral downstream-shaped fixture, stated in solver-native dimensions:
/// 12 items x 3 candidates each, 12 pairwise conflicts across neighbouring
/// items, 24 unary costs, 4 binary tuple costs, sparse objective structure,
/// pool of 3 under an unbounded budget. Cost values form a base-4 positional
/// encoding (candidate j of item i costs j * 4^i, tuple k costs 4^(12+k)), so
/// every assignment has a unique total score: the ranked-pool parity oracle
/// is exact because no score ties exist.
fn downstream_shaped_problem() -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new("downstream-shaped");
    for index in 0_u32..12 {
        problem = problem.with_item(item(
            &format!("item:{index:02}"),
            vec![candidate("c:0"), candidate("c:1"), candidate("c:2")],
        ));
    }
    for index in 0_u32..12 {
        let next = if index == 11 { 0 } else { index + 1 };
        problem = problem.with_conflict(CandidateConflict::new(
            reference(&format!("item:{index:02}"), "c:0"),
            reference(&format!("item:{next:02}"), "c:0"),
        ));
    }
    for index in 0..12_u32 {
        let place = 4_i64.pow(index);
        for (candidate_id, weight) in [("c:1", 1_i64), ("c:2", 2_i64)] {
            problem = problem.with_cost(CandidateCost::new(
                reference(&format!("item:{index:02}"), candidate_id),
                format!("preference:{index:02}:{candidate_id}").as_str(),
                1,
                weight * place,
                "base-4 positional cost keeps every assignment score unique",
            ));
        }
    }
    for index in 0..4_u32 {
        let left = usize::try_from(index * 3).expect("small fixture index fits usize");
        let right = left + 2;
        problem = problem.with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([
                    reference(&format!("item:{left:02}"), "c:0"),
                    reference(&format!("item:{right:02}"), "c:0"),
                ])
                .feature(format!("pairing:{index}").as_str())
                .weight(1)
                .value(4_i64.pow(12 + index))
                .description("unique-power tuple penalty on paired head candidates")
                .sources([CandidateCostSource::new("fixture:downstream-shaped")])
                .build(),
        );
    }
    problem
}

fn pool_pair(
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
    requested: NonZeroUsize,
) -> (CandidateSelectionPoolReport, CandidateSelectionPoolReport) {
    let first = solve_pool(
        &PumpkinCandidateSelectionBackend,
        problem,
        budget,
        requested,
    );
    let repeated = solve_pool(
        &PumpkinCandidateSelectionBackend,
        problem,
        budget,
        requested,
    );
    (first, repeated)
}

fn assert_pool_parity(
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
    requested: NonZeroUsize,
) {
    let (reused, baseline) = pool_pair(problem, budget, requested);
    assert_eq!(reused.problem(), baseline.problem());
    assert_eq!(reused.backend(), baseline.backend());
    assert_eq!(
        reused.status(),
        baseline.status(),
        "status for {}",
        problem.name
    );
    assert_eq!(
        reused.pool_status(),
        baseline.pool_status(),
        "pool status for {}",
        problem.name
    );
    assert_eq!(reused.requested_count(), baseline.requested_count());
    assert_eq!(reused.returned_count(), baseline.returned_count());
    assert_eq!(reused.deduplicated_count(), baseline.deduplicated_count());
    assert_eq!(reused.assignments_visited(), baseline.assignments_visited());
    assert_eq!(
        reused.solutions(),
        baseline.solutions(),
        "ranked solutions for {}",
        problem.name
    );
    assert_eq!(reused.evidence(), baseline.evidence());
}

#[test]
fn production_pool_is_repeatable_on_exhausted_exact_pool() {
    assert_pool_parity(
        &exact_two_solution_problem(),
        CpSolveBudget::unbounded(),
        pool_up_to(2),
    );
    assert_pool_parity(
        &exact_two_solution_problem(),
        CpSolveBudget::unbounded(),
        pool_up_to(4),
    );
}

#[test]
fn production_pool_is_repeatable_on_ranked_cost_pool() {
    assert_pool_parity(
        &tiny_selection_problem(),
        CpSolveBudget::unbounded(),
        pool_up_to(2),
    );
    assert_pool_parity(
        &tiny_selection_problem(),
        CpSolveBudget::unbounded(),
        pool_up_to(3),
    );
}

#[test]
fn production_pool_is_repeatable_on_tuple_cost_pool() {
    assert_pool_parity(
        &tuple_cost_pool_problem(),
        CpSolveBudget::unbounded(),
        pool_up_to(2),
    );
    assert_pool_parity(
        &tuple_cost_pool_problem(),
        CpSolveBudget::unbounded(),
        pool_up_to(4),
    );
}

#[test]
fn production_pool_is_repeatable_on_downstream_shaped_pool() {
    let problem = downstream_shaped_problem();
    assert_pool_parity(&problem, CpSolveBudget::unbounded(), pool_up_to(3));
    let (reused, baseline) = pool_pair(&problem, CpSolveBudget::unbounded(), pool_up_to(3));
    let metrics = reused.pool_metrics().expect("reuse metrics");
    assert_eq!(metrics.translation_count, 4);
    let baseline_metrics = baseline.pool_metrics().expect("baseline metrics");
    assert_eq!(
        metrics.translation_count,
        baseline_metrics.translation_count
    );
    assert_eq!(
        metrics.exclusion_post_count,
        baseline_metrics.exclusion_post_count
    );
    assert_eq!(metrics.solve_count, baseline_metrics.solve_count);
}

#[test]
fn production_pool_budget_truncation_is_repeatable() {
    let (reused, baseline) = pool_pair(
        &tiny_selection_problem(),
        CpSolveBudget::TimeLimit(Duration::ZERO),
        pool_up_to(3),
    );

    assert_eq!(reused.status(), CandidateSelectionStatus::Unknown);
    assert_eq!(
        reused.pool_status(),
        CandidateSelectionPoolStatus::Truncated
    );
    assert_eq!(reused.returned_count(), 0);
    assert_eq!(reused.status(), baseline.status());
    assert_eq!(reused.pool_status(), baseline.pool_status());
    assert_eq!(reused.returned_count(), baseline.returned_count());
}

#[test]
fn fresh_pool_replays_exclusions_without_leaking_canonical_fixes() {
    let (reused, baseline) = pool_pair(
        &exact_two_solution_problem(),
        CpSolveBudget::unbounded(),
        pool_up_to(2),
    );

    let Some(metrics) = reused.pool_metrics() else {
        panic!("expected pool metrics on the reusing path");
    };
    // Two returned solutions require two canonical solves. A third fresh
    // translation replays both exclusions and proves exhaustion at the root.
    assert_eq!(metrics.translation_count, 3);
    assert_eq!(metrics.exclusion_post_count, 3);
    assert_eq!(metrics.solve_count, 2);

    let Some(baseline_metrics) = baseline.pool_metrics() else {
        panic!("expected pool metrics on the retranslating baseline");
    };
    assert_eq!(
        metrics.translation_count,
        baseline_metrics.translation_count
    );
    assert_eq!(
        metrics.exclusion_post_count,
        baseline_metrics.exclusion_post_count
    );
    assert_eq!(metrics.solve_count, baseline_metrics.solve_count);
}

#[test]
fn fresh_pool_records_internal_canonical_subsolve_counters() {
    let report = solve_pool(
        &PumpkinCandidateSelectionBackend,
        &tiny_selection_problem(),
        CpSolveBudget::unbounded(),
        pool_up_to(2),
    );

    assert_eq!(
        report.pool_status(),
        CandidateSelectionPoolStatus::Truncated
    );
    assert_eq!(report.returned_count(), 2);
    let Some(metrics) = report.pool_metrics() else {
        panic!("expected pool metrics on the production pool path");
    };
    assert_eq!(metrics.translation_count, 3);
    assert_eq!(metrics.exclusion_post_count, 3);
    // Each slot performs one semantic plus two public-ID rank optimizations.
    assert_eq!(metrics.solve_count, 9);
}
