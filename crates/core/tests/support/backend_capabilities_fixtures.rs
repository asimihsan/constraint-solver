// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared model builders for backend capability integration tests.

#![allow(
    clippy::redundant_pub_crate,
    unreachable_pub,
    reason = "Path-imported test helpers are intentionally exported to their parent fixture."
)]

use constraint_solver_core::{
    CandidateConflict, CandidateCost, CandidateCostSource, CandidateRef,
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionProblem,
    CandidateTupleCost, CpSolveBudget, EntityId, FeatureKey, RepairMode, RepairModel,
};

#[path = "normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

pub fn candidate(item: &str, candidate: &str) -> CandidateRef {
    CandidateRef::new(item, candidate)
}

pub fn repair_subproblem(
    maybe_model: Option<CandidateSelectionProblem>,
    assignment_limit: u64,
    mode: RepairMode,
) -> constraint_solver_core::RepairSubproblem {
    let mut subproblem = constraint_solver_core::RepairSubproblem::new(
        "repair",
        vec![EntityId::from("left"), EntityId::from("right")],
        normalized_score(0, 0),
    )
    .with_budget(CpSolveBudget::assignment_limit(assignment_limit))
    .with_mode(mode);
    if let Some(problem) = maybe_model {
        subproblem = subproblem.with_model(RepairModel::CandidateSelection(problem));
    }
    subproblem
}

pub fn feasible_problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("labels")
        .with_item(item("left", ["bad", "ok"]))
        .with_item(item("right", ["bad", "ok"]))
        .with_conflict(CandidateConflict::new(
            candidate("left", "bad"),
            candidate("right", "bad"),
        ))
        .with_cost(CandidateCost::new(
            candidate("left", "bad"),
            FeatureKey::from("left-bad"),
            1,
            5,
            "left overlap",
        ))
        .with_cost(CandidateCost::new(
            candidate("left", "ok"),
            FeatureKey::from("left-ok"),
            1,
            2,
            "left detour",
        ))
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([candidate("left", "ok"), candidate("right", "ok")])
                .feature(FeatureKey::from("ok-pair"))
                .weight(1)
                .value(-1)
                .description("coherent pair")
                .sources([CandidateCostSource::new("fixture:capabilities")])
                .build(),
        )
}

pub fn infeasible_problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("impossible")
        .with_item(item("left", ["bad"]))
        .with_item(item("right", ["bad"]))
        .with_conflict(CandidateConflict::new(
            candidate("left", "bad"),
            candidate("right", "bad"),
        ))
}

pub fn item(
    id: &str,
    candidates: impl IntoIterator<Item = &'static str>,
) -> CandidateSelectionItem {
    CandidateSelectionItem::new(
        id,
        candidates
            .into_iter()
            .map(CandidateSelectionCandidate::new)
            .collect(),
    )
}
