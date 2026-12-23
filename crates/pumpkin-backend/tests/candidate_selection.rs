// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Pumpkin candidate-selection backend tests.

use std::{num::NonZeroUsize, time::Duration};

use constraint_solver_core::{
    BackendEncodingKind, BackendEvidence, BackendSlot, CandidateConflict, CandidateCost,
    CandidateRef, CandidateSelectionBackend as _, CandidateSelectionCandidate,
    CandidateSelectionItem, CandidateSelectionPoolPolicy, CandidateSelectionPoolReport,
    CandidateSelectionPoolRequest, CandidateSelectionPoolStatus, CandidateSelectionProblem,
    CandidateSelectionReport, CandidateSelectionSolveRequest, CandidateSelectionStatus,
    CandidateSelectionTerminalCause, CandidateSelectionValidationCause, CpSolveBudget, EntityId,
    SmallCandidateSelectionBackend, ValidatedCandidateModel,
};
use constraint_solver_pumpkin_backend::PumpkinCandidateSelectionBackend;

#[path = "support/candidate_assertions.rs"]
mod candidate_assertions;
#[path = "support/candidate_request.rs"]
mod candidate_request;
#[path = "../../core/tests/support/randomized_models.rs"]
mod public_randomized_models;
#[path = "support/randomized_models.rs"]
mod randomized_models;
use candidate_assertions::assert_valid_candidate_report;
use candidate_request::{pool_report as solve_pool, report as solve_candidate};

const PREMERGE_GENERATED_ASSIGNMENT_CAP: u64 = 64;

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
            reference("route:a", "path:direct"),
            "preference:a:direct",
            1,
            0,
            "a direct cost",
        ))
        .with_cost(CandidateCost::new(
            reference("route:b", "path:detour"),
            "preference:b:detour",
            1,
            1,
            "b detour cost",
        ))
        .with_cost(CandidateCost::new(
            reference("route:b", "path:direct"),
            "preference:b:direct",
            1,
            0,
            "b direct cost",
        ))
}

fn exact_two_solution_problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("exact-two-selection").with_item(item(
        "route:a",
        vec![candidate("path:upper"), candidate("path:lower")],
    ))
}

#[test]
fn pumpkin_candidate_selection_matches_small_backend_on_supported_problem() {
    let problem = tiny_selection_problem();
    let small = solve_candidate(
        &SmallCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );
    let pumpkin = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );

    assert_eq!(small.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(pumpkin.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(pumpkin.assignment(), small.assignment());
    assert_eq!(pumpkin.score(), small.score());
    assert_eq!(pumpkin.assignments_visited(), None);
    assert!(pumpkin.evidence().iter().any(|entry| *entry
        == BackendEvidence::EncodingKind {
            backend: BackendSlot::new(1),
            kind: BackendEncodingKind::DenseOrdinals,
        }));
    let Some(assignment) = pumpkin.assignment() else {
        panic!("pumpkin should return a selected assignment");
    };
    assert_eq!(
        assignment.get("route:a"),
        Some(&EntityId::from("path:direct"))
    );
    assert_eq!(
        assignment.get("route:b"),
        Some(&EntityId::from("path:detour"))
    );
}

#[test]
fn pumpkin_candidate_selection_pool_marks_exact_pool_exhausted() {
    let problem = exact_two_solution_problem();
    let report = solve_pool(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
        pool_up_to(2),
    );

    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        report.pool_status(),
        CandidateSelectionPoolStatus::Exhausted
    );
    assert_eq!(report.requested_count(), 2);
    assert_eq!(report.returned_count(), 2);
}

#[test]
fn pumpkin_candidate_selection_returns_ranked_solution_pool() {
    let problem = tiny_selection_problem();
    let report = solve_pool(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
        pool_up_to(2),
    );

    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        report.pool_status(),
        CandidateSelectionPoolStatus::Truncated
    );
    assert_eq!(report.requested_count(), 2);
    assert_eq!(report.returned_count(), 2);
    assert_eq!(
        report
            .solutions()
            .iter()
            .map(|solution| solution.rank)
            .collect::<Vec<_>>(),
        vec![0, 1]
    );
    assert_eq!(report.solutions()[0].score().values(), [0, 1]);
    assert_eq!(
        report.solutions()[0].assignment().get("route:a"),
        Some(&EntityId::from("path:direct"))
    );
    assert_eq!(
        report.solutions()[0].assignment().get("route:b"),
        Some(&EntityId::from("path:detour"))
    );
    assert_eq!(report.solutions()[1].score().values(), [0, 4]);
    assert_eq!(
        report.solutions()[1].assignment().get("route:a"),
        Some(&EntityId::from("path:detour"))
    );
    assert_eq!(
        report.solutions()[1].assignment().get("route:b"),
        Some(&EntityId::from("path:direct"))
    );
}

#[test]
fn pumpkin_candidate_selection_solves_satisfiable_no_cost_problem() {
    let problem = CandidateSelectionProblem::new("no-cost")
        .with_item(item(
            "route:alpha",
            vec![candidate("path:wide"), candidate("path:narrow")],
        ))
        .with_item(item(
            "route:beta",
            vec![candidate("path:upper"), candidate("path:lower")],
        ))
        .with_conflict(CandidateConflict::new(
            reference("route:alpha", "path:narrow"),
            reference("route:beta", "path:lower"),
        ));
    let report = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );

    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(report.assignments_visited(), None);
    assert_eq!(
        report
            .score()
            .map(constraint_solver_core::MultiLevelScore::values),
        Some([0, 0].as_slice())
    );
    let Some(assignment) = report.assignment() else {
        panic!("pumpkin should return a selected assignment");
    };
    assert!(assignment.get("route:alpha").is_some());
    assert!(assignment.get("route:beta").is_some());
    assert!(
        !(assignment.get("route:alpha") == Some(&EntityId::from("path:narrow"))
            && assignment.get("route:beta") == Some(&EntityId::from("path:lower")))
    );
}

#[test]
fn pumpkin_candidate_selection_reports_infeasible_conflicts() {
    let problem = CandidateSelectionProblem::new("impossible")
        .with_item(item("a", vec![candidate("only")]))
        .with_item(item("b", vec![candidate("only")]))
        .with_conflict(CandidateConflict::new(
            reference("a", "only"),
            reference("b", "only"),
        ));
    let report = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );

    assert_eq!(report.status(), CandidateSelectionStatus::Infeasible);
    assert_eq!(report.assignment(), None);
    assert_eq!(report.score(), None);
}

#[test]
fn candidate_request_rejects_malformed_problem_before_backend_dispatch() {
    let duplicate_item = CandidateSelectionProblem::new("duplicate-item")
        .with_item(item("a", vec![candidate("one")]))
        .with_item(item("a", vec![candidate("two")]));
    let error =
        ValidatedCandidateModel::new(&duplicate_item).expect_err("duplicate item is invalid");
    assert!(error.to_string().contains("duplicate item"));
}

#[test]
fn pumpkin_candidate_selection_budget_support_matches_backend_capability() {
    let problem = tiny_selection_problem();
    let unsupported = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::assignment_limit(1),
    );
    let timed = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::time_limit(Duration::from_secs(1)),
    );

    assert!(matches!(
        unsupported.status(),
        CandidateSelectionStatus::Unsupported { .. }
    ));
    let unsupported_wire = serde_json::to_string(&unsupported).expect("serialize unsupported");
    let restored: CandidateSelectionReport =
        serde_json::from_str(&unsupported_wire).expect("unsupported report roundtrip");
    assert_eq!(unsupported, restored);
    let unsupported_pool = solve_pool(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::assignment_limit(1),
        pool_up_to(2),
    );
    let pool_wire = serde_json::to_string(&unsupported_pool).expect("serialize unsupported pool");
    let restored_pool: CandidateSelectionPoolReport =
        serde_json::from_str(&pool_wire).expect("unsupported pool roundtrip");
    assert_eq!(unsupported_pool, restored_pool);
    assert!(
        matches!(
            timed.status(),
            CandidateSelectionStatus::Optimal
                | CandidateSelectionStatus::Feasible
                | CandidateSelectionStatus::Unknown
        ),
        "time-limited Pumpkin solve should be accepted, got {:?}",
        timed.status()
    );
}

#[test]
fn pumpkin_typed_refusal_names_unsupported_assignment_coverage_policy() {
    let problem = exact_two_solution_problem();
    let request = CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(&problem).expect("valid candidate fixture"))
        .budget(CpSolveBudget::unbounded())
        .pool(CandidateSelectionPoolRequest::new(
            pool_up_to(2),
            CandidateSelectionPoolPolicy::AssignmentCoverage,
        ))
        .build();
    let report = PumpkinCandidateSelectionBackend
        .solve_request(request)
        .into_report();

    assert!(matches!(
        report.status(),
        CandidateSelectionStatus::Unsupported { .. }
    ));
    assert!(report.evidence().iter().any(|evidence| matches!(
        evidence,
        BackendEvidence::CandidateSelectionTerminalCause {
            cause: CandidateSelectionTerminalCause::UnsupportedPoolPolicy {
                policy: CandidateSelectionPoolPolicy::AssignmentCoverage
            },
            ..
        }
    )));
}

#[test]
fn pumpkin_candidate_selection_zero_time_budget_reports_early_termination() {
    let item_count: usize = 256;
    let mut problem = CandidateSelectionProblem::new("zero-time-budget");
    for index in 0..item_count {
        let item_id = format!("route:{index}");
        problem = problem
            .with_item(item(
                &item_id,
                vec![candidate("cheap"), candidate("expensive")],
            ))
            .with_cost(CandidateCost::new(
                reference(&item_id, "cheap"),
                format!("cost:{index}:cheap"),
                1,
                0,
                "cheap path",
            ))
            .with_cost(CandidateCost::new(
                reference(&item_id, "expensive"),
                format!("cost:{index}:expensive"),
                1,
                1,
                "expensive path",
            ));
    }
    let report = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::time_limit(Duration::ZERO),
    );

    assert!(
        matches!(
            report.status(),
            CandidateSelectionStatus::Feasible | CandidateSelectionStatus::Unknown
        ),
        "expired time budget should stop before proof of optimality, got {:?}",
        report.status()
    );
}

#[test]
fn pumpkin_candidate_selection_preserves_negative_cost_semantics() {
    let problem = CandidateSelectionProblem::new("negative-cost")
        .with_item(item("route:a", vec![candidate("cheap"), candidate("base")]))
        .with_cost(CandidateCost::new(
            reference("route:a", "cheap"),
            "negative-cost",
            1,
            -5,
            "negative preference",
        ));
    let small = solve_candidate(
        &SmallCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );
    let pumpkin = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );

    assert_eq!(pumpkin.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(pumpkin.assignment(), small.assignment());
    assert_eq!(pumpkin.score(), small.score());
    assert_eq!(
        pumpkin
            .score()
            .map(constraint_solver_core::MultiLevelScore::values),
        Some([0, -5].as_slice())
    );
}

#[test]
fn pumpkin_candidate_selection_aggregates_multiple_cost_terms() {
    let problem = CandidateSelectionProblem::new("aggregate-costs")
        .with_item(item(
            "route:a",
            vec![candidate("two-terms"), candidate("one-term")],
        ))
        .with_cost(CandidateCost::new(
            reference("route:a", "two-terms"),
            "feature:one",
            1,
            3,
            "first cost",
        ))
        .with_cost(CandidateCost::new(
            reference("route:a", "two-terms"),
            "feature:two",
            2,
            2,
            "second cost",
        ))
        .with_cost(CandidateCost::new(
            reference("route:a", "one-term"),
            "feature:three",
            1,
            4,
            "third cost",
        ));
    let small = solve_candidate(
        &SmallCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );
    let pumpkin = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );

    assert_eq!(pumpkin.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(pumpkin.assignment(), small.assignment());
    assert_eq!(pumpkin.score(), small.score());
    assert_eq!(
        pumpkin
            .assignment()
            .as_ref()
            .and_then(|assignment| assignment.get("route:a")),
        Some(&EntityId::from("one-term"))
    );
    assert_eq!(
        pumpkin
            .score()
            .map(constraint_solver_core::MultiLevelScore::values),
        Some([0, 4].as_slice())
    );
}

#[test]
fn pumpkin_candidate_selection_rejects_objective_overflow() {
    let problem = CandidateSelectionProblem::new("overflow")
        .with_item(item("a", vec![candidate("x")]))
        .with_cost(CandidateCost::new(
            reference("a", "x"),
            "overflow",
            2,
            i64::MAX,
            "overflow",
        ));
    let error = ValidatedCandidateModel::new(&problem).expect_err("overflow must fail validation");
    assert!(matches!(
        error.validation_cause(),
        CandidateSelectionValidationCause::ContributionOverflow { feature }
            if feature.as_str() == "overflow"
    ));
}

#[test]
fn pumpkin_candidate_selection_matches_small_backend_on_generated_supported_problems() {
    for case in public_randomized_models::generated_candidate_cases() {
        let label = case.metadata.label();
        assert!(
            case.assignment_limit <= PREMERGE_GENERATED_ASSIGNMENT_CAP,
            "{label} exceeds the pre-merge randomized search cap"
        );
        let Ok(lowering) = case.model.lower_to_candidate_selection_problem() else {
            panic!("{label} should lower through public ModelIr to candidate selection");
        };
        let problem = &lowering.problem;
        let budget = CpSolveBudget::unbounded();
        let small = solve_candidate(&SmallCandidateSelectionBackend, problem, budget);
        let pumpkin = solve_candidate(&PumpkinCandidateSelectionBackend, problem, budget);
        assert!(
            !matches!(
                pumpkin.status(),
                CandidateSelectionStatus::Unsupported { .. }
            ),
            "{label} should be supported: {:?}",
            pumpkin.status()
        );

        assert_eq!(pumpkin.status(), small.status(), "{label}");
        assert_eq!(pumpkin.score(), small.score(), "{label}");
        assert_valid_candidate_report(problem, &small, &label);
        assert_valid_candidate_report(problem, &pumpkin, &label);
    }
}

#[test]
fn generated_candidate_objective_overflow_is_quantized_rather_than_refused() {
    // Fit the over-range objective and report the approximation. Refusing the
    // objective would prevent candidate enumeration for this generated problem.
    let case = randomized_models::candidate_objective_overflow_case(547);
    let label = case.metadata.label();

    let report = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &case.problem,
        CpSolveBudget::unbounded(),
    );
    assert!(
        !matches!(
            report.status(),
            CandidateSelectionStatus::Unsupported { .. }
        ),
        "{label} must not refuse an over-range objective: {:?}",
        report.status()
    );
    let quantization = report
        .evidence()
        .iter()
        .find_map(BackendEvidence::objective_weight_quantization);
    let Some((weight_quantum, absolute_error_bound)) = quantization else {
        panic!(
            "{label} must declare its approximation: {:?}",
            report.evidence()
        )
    };
    assert!(
        weight_quantum > 1_i64,
        "{label} quantum was {weight_quantum}"
    );
    assert!(
        absolute_error_bound > 0_i64,
        "{label} declared a quantum with no error bound"
    );
}
