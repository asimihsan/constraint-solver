// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Pumpkin candidate-selection tuple-cost backend tests.

use std::num::NonZeroUsize;

use constraint_solver_core::{
    CandidateConflict, CandidateCost, CandidateCostSource, CandidateRef,
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionPoolStatus,
    CandidateSelectionProblem, CandidateSelectionRepairBackend, CandidateSelectionStatus,
    CandidateTupleCost, CpSolveBudget, EntityId, RepairAssignment, RepairBackend as _, RepairMode,
    RepairModel, RepairResult, SmallCandidateSelectionBackend, lns::extract_subproblem,
};
use constraint_solver_pumpkin_backend::PumpkinCandidateSelectionBackend;

#[path = "support/candidate_request.rs"]
mod candidate_request;
#[path = "../../core/tests/support/normalized_score.rs"]
mod normalized_score_support;
use candidate_request::{pool_report as solve_pool, report as solve_candidate};
use normalized_score_support::normalized_score as feasible_score;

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

#[test]
fn pumpkin_candidate_selection_matches_small_backend_on_arity_two_tuple_cost() {
    let problem = CandidateSelectionProblem::new("arity-two-tuple-cost")
        .with_item(item("a", vec![candidate("left"), candidate("right")]))
        .with_item(item("b", vec![candidate("left"), candidate("right")]))
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([reference("a", "right"), reference("b", "right")])
                .feature("tuple-cost:arity-two")
                .weight(1)
                .value(-1)
                .description("arity-two tuple cost")
                .sources([CandidateCostSource::new("fixture:pumpkin-runtime")])
                .build(),
        );

    let small = solve_candidate(
        &SmallCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );
    let report = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );

    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(report.assignment(), small.assignment());
    assert_eq!(report.score(), small.score());
    assert_eq!(
        report
            .score()
            .map(constraint_solver_core::MultiLevelScore::values),
        Some([0, -1].as_slice())
    );
}

#[test]
fn pumpkin_candidate_selection_matches_small_backend_on_arity_three_tuple_cost() {
    let problem = CandidateSelectionProblem::new("arity-three-tuple-cost")
        .with_item(item("a", vec![candidate("off"), candidate("on")]))
        .with_item(item("b", vec![candidate("off"), candidate("on")]))
        .with_item(item("c", vec![candidate("off"), candidate("on")]))
        .with_cost(CandidateCost::new(
            reference("a", "on"),
            "unary:a:on",
            1,
            1,
            "small unary cost to prove tuple reward wins",
        ))
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([
                    reference("a", "on"),
                    reference("b", "on"),
                    reference("c", "on"),
                ])
                .feature("tuple-cost:arity-three")
                .weight(1)
                .value(-9)
                .description("arity-three tuple reward")
                .sources([CandidateCostSource::new("fixture:pumpkin-runtime")])
                .build(),
        );

    let small = solve_candidate(
        &SmallCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );
    let report = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );

    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(report.assignment(), small.assignment());
    assert_eq!(report.score(), small.score());
    assert_eq!(
        report
            .score()
            .map(constraint_solver_core::MultiLevelScore::values),
        Some([0, -8].as_slice())
    );
}

#[test]
fn pumpkin_candidate_selection_matches_small_backend_on_positive_tuple_penalty() {
    let problem = CandidateSelectionProblem::new("positive-tuple-penalty")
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
                .feature("tuple-cost:positive-penalty")
                .weight(1)
                .value(8)
                .description("positive tuple penalty steers away from selecting both rights")
                .sources([CandidateCostSource::new("fixture:pumpkin-runtime")])
                .build(),
        );

    let small = solve_candidate(
        &SmallCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );
    let report = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );

    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(report.assignment(), small.assignment());
    assert_eq!(report.score(), small.score());
    assert_eq!(
        report
            .assignment()
            .as_ref()
            .and_then(|assignment| assignment.get("a")),
        Some(&EntityId::from("right"))
    );
    assert_eq!(
        report
            .assignment()
            .as_ref()
            .and_then(|assignment| assignment.get("b")),
        Some(&EntityId::from("left"))
    );
    assert_eq!(
        report
            .score()
            .map(constraint_solver_core::MultiLevelScore::values),
        Some([0, -4].as_slice())
    );
}

#[test]
fn pumpkin_candidate_selection_pool_includes_tuple_cost_alternatives() {
    let problem = CandidateSelectionProblem::new("tuple-cost-pool")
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
        );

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
    assert_eq!(report.returned_count(), 2);
    assert_eq!(report.solutions()[0].score().values(), [0, -4]);
    assert_eq!(
        report.solutions()[0].assignment().get("a"),
        Some(&EntityId::from("right"))
    );
    assert_eq!(
        report.solutions()[0].assignment().get("b"),
        Some(&EntityId::from("left"))
    );
    assert_eq!(report.solutions()[1].score().values(), [0, -2]);
    assert_eq!(
        report.solutions()[1].assignment().get("a"),
        Some(&EntityId::from("left"))
    );
    assert_eq!(
        report.solutions()[1].assignment().get("b"),
        Some(&EntityId::from("right"))
    );
}

#[test]
fn pumpkin_candidate_selection_repair_backend_solves_tuple_cost_subproblem() {
    let problem = CandidateSelectionProblem::new("tuple-cost-repair")
        .with_item(item("label:left", vec![candidate("bad"), candidate("ok")]))
        .with_item(item("label:right", vec![candidate("bad"), candidate("ok")]))
        .with_conflict(CandidateConflict::new(
            reference("label:left", "bad"),
            reference("label:right", "bad"),
        ))
        .with_cost(CandidateCost::new(
            reference("label:left", "ok"),
            "left:ok",
            1,
            2,
            "left ok cost",
        ))
        .with_cost(CandidateCost::new(
            reference("label:right", "ok"),
            "right:ok",
            1,
            3,
            "right ok cost",
        ))
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([
                    reference("label:left", "bad"),
                    reference("label:right", "ok"),
                ])
                .feature("tuple-cost:repair")
                .weight(1)
                .value(-7)
                .description("tuple reward that must survive repair backend adaptation")
                .sources([CandidateCostSource::new("fixture:pumpkin-repair")])
                .build(),
        );
    let subproblem = extract_subproblem(
        "tuple-cost-repair",
        vec![EntityId::from("label:left"), EntityId::from("label:right")],
        feasible_score(1, 0),
    )
    .with_mode(RepairMode::Feasibility)
    .with_budget(CpSolveBudget::unbounded())
    .with_model(RepairModel::CandidateSelection(problem));
    let backend = CandidateSelectionRepairBackend::new(PumpkinCandidateSelectionBackend);

    let result = backend.repair(&subproblem);

    let RepairResult::Repaired {
        assignment,
        score_estimate,
        ..
    } = result
    else {
        panic!("expected Pumpkin tuple-cost repair, got {result:?}");
    };
    let RepairAssignment::CandidateSelection(repair_assignment) = assignment else {
        panic!("expected candidate-selection assignment");
    };
    assert_eq!(
        repair_assignment.get("label:left"),
        Some(&EntityId::from("bad"))
    );
    assert_eq!(
        repair_assignment.get("label:right"),
        Some(&EntityId::from("ok"))
    );
    assert_eq!(
        score_estimate.map(|score| score.values().to_vec()),
        Some(vec![0, -4])
    );
}
