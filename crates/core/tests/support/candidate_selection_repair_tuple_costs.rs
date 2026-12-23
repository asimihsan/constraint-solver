// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Candidate-selection tuple-cost repair-pool contract tests.

use std::num::NonZeroUsize;

use constraint_solver_core::{
    CandidateConflict, CandidateCost, CandidateCostSource, CandidateRef,
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionProblem,
    CandidateSelectionRepairBackend, CandidateTupleCost, CpSolveBudget, EntityId, FeatureKey,
    RepairAssignment, RepairBatchBackend as _, RepairMode, RepairModel, RepairPoolOptions,
    SmallCandidateSelectionBackend, lns::extract_subproblem,
};

#[path = "normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

const LEFT: &str = "label:left";
const RIGHT: &str = "label:right";
const LEFT_BAD: &str = "candidate:left-bad";
const LEFT_OK: &str = "candidate:left-ok";
const RIGHT_BAD: &str = "candidate:right-bad";
const RIGHT_OK: &str = "candidate:right-ok";

#[test]
fn candidate_selection_repair_batch_orders_k_best_with_tuple_costs() {
    let backend = CandidateSelectionRepairBackend::new(SmallCandidateSelectionBackend);
    let subproblem =
        candidate_subproblem(tuple_cost_problem(), 16).with_repair_pool(repair_pool_up_to(2));

    let batch = backend.repair_batch(&subproblem);

    let candidates = batch.candidates().expect("tuple-cost batch has candidates");
    assert_eq!(candidates.len(), 2);
    assert_eq!(
        selected_candidate(&candidates.first, LEFT),
        Some(EntityId::from(LEFT_BAD))
    );
    assert_eq!(
        selected_candidate(&candidates.first, RIGHT),
        Some(EntityId::from(RIGHT_OK))
    );
    assert_eq!(
        candidates
            .first
            .score_estimate
            .as_ref()
            .map(constraint_solver_core::MultiLevelScore::values),
        Some(&[0, -4][..])
    );
    assert_eq!(
        selected_candidate(&candidates.rest[0], LEFT),
        Some(EntityId::from(LEFT_OK))
    );
    assert_eq!(
        selected_candidate(&candidates.rest[0], RIGHT),
        Some(EntityId::from(RIGHT_BAD))
    );
    assert_eq!(
        candidates.rest[0]
            .score_estimate
            .as_ref()
            .map(constraint_solver_core::MultiLevelScore::values),
        Some(&[0, 2][..])
    );
}

fn candidate_subproblem(
    problem: CandidateSelectionProblem,
    assignment_limit: u64,
) -> constraint_solver_core::RepairSubproblem {
    extract_subproblem(
        "label-repair",
        vec![EntityId::from(LEFT), EntityId::from(RIGHT)],
        normalized_score(1, 0),
    )
    .with_mode(RepairMode::Feasibility)
    .with_budget(CpSolveBudget::assignment_limit(assignment_limit))
    .with_model(RepairModel::CandidateSelection(problem))
}

const fn repair_pool_up_to(max_candidate_count: usize) -> RepairPoolOptions {
    let requested_max = match NonZeroUsize::new(max_candidate_count) {
        Some(non_zero_max) => non_zero_max,
        None => NonZeroUsize::MIN,
    };
    RepairPoolOptions::up_to(requested_max)
}

fn selected_candidate(
    candidate: &constraint_solver_core::RepairCandidate,
    item: &str,
) -> Option<EntityId> {
    match &candidate.assignment {
        RepairAssignment::CandidateSelection(assignment) => assignment.get(item).cloned(),
        RepairAssignment::FiniteDomain(_) => None,
    }
}

fn tuple_cost_problem() -> CandidateSelectionProblem {
    feasible_problem().with_tuple_cost(
        CandidateTupleCost::builder()
            .candidates([
                CandidateRef::new(LEFT, LEFT_BAD),
                CandidateRef::new(RIGHT, RIGHT_OK),
            ])
            .feature(FeatureKey::from("tuple-surrogate-preference"))
            .weight(1)
            .value(-7)
            .description("tuple surrogate preference for the cross assignment")
            .sources([CandidateCostSource::new("fixture:tuple-cost-repair-pool")])
            .build(),
    )
}

fn feasible_problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("label-placement-repair")
        .with_item(CandidateSelectionItem::new(
            LEFT,
            vec![
                CandidateSelectionCandidate::new(LEFT_BAD),
                CandidateSelectionCandidate::new(LEFT_OK),
            ],
        ))
        .with_item(CandidateSelectionItem::new(
            RIGHT,
            vec![
                CandidateSelectionCandidate::new(RIGHT_BAD),
                CandidateSelectionCandidate::new(RIGHT_OK),
            ],
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new(LEFT, LEFT_BAD),
            CandidateRef::new(RIGHT, RIGHT_BAD),
        ))
        .with_cost(cost(LEFT, LEFT_BAD, "left-preference", 0))
        .with_cost(cost(LEFT, LEFT_OK, "left-detour", 2))
        .with_cost(cost(RIGHT, RIGHT_BAD, "right-preference", 0))
        .with_cost(cost(RIGHT, RIGHT_OK, "right-detour", 3))
}

fn cost(item: &str, candidate: &str, feature: &str, value: i64) -> CandidateCost {
    CandidateCost::new(
        CandidateRef::new(item, candidate),
        FeatureKey::from(feature),
        1,
        value,
        format!("cost for {item} {candidate}"),
    )
}
