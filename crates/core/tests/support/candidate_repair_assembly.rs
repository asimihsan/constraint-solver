// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    missing_docs,
    clippy::new_without_default,
    clippy::panic,
    unreachable_pub,
    reason = "Shared integration-test fixtures are documented by the contract tests that use them."
)]

#[path = "normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use constraint_solver_core::{
    CandidateConflict, CandidateCost, CandidateCostSource, CandidateRef,
    CandidateSelectionAssignment, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionProblem, CandidateSelectionRepairAssembly,
    CandidateSelectionRepairAssemblyError, CandidateTupleCost, CpSolveBudget, EntityId, FeatureKey,
    LnsProblem, LnsRepairBuildFailure, NeighborhoodScope, RegionKey, RepairEvidence, RepairMode,
    RepairModel, RepairSubproblem,
};

pub const LABEL: &str = "label:alpha";
pub const ROUTE: &str = "route:alpha";
pub const CONTEXT: &str = "context:diagram-boundary";
pub const MISSING: &str = "label:missing";
pub const LABEL_NORTH: &str = "candidate:label-north";
pub const LABEL_SOUTH: &str = "candidate:label-south";
pub const ROUTE_DIRECT: &str = "candidate:route-direct";
pub const ROUTE_DETOUR: &str = "candidate:route-detour";
pub const CONTEXT_STABLE: &str = "candidate:context-stable";
pub const CONTEXT_SHIFTED: &str = "candidate:context-shifted";

pub fn current_score_fixture() -> constraint_solver_core::EvaluatedScore {
    normalized_score(2, 0)
}

#[derive(Clone, Debug)]
pub struct ScopedCandidateDomain {
    problem: CandidateSelectionProblem,
    reference_assignment: CandidateSelectionAssignment,
}

impl ScopedCandidateDomain {
    pub fn new() -> Self {
        Self {
            problem: full_problem(),
            reference_assignment: reference_assignment(),
        }
    }
}

impl LnsProblem for ScopedCandidateDomain {
    type RepairUndo = ();
    type StateSnapshot = constraint_solver_core::NoLnsStateSnapshot;

    fn fixture_name(&self) -> &str {
        "scoped-candidate-domain"
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        current_score_fixture()
    }

    fn build_repair_subproblem(
        &self,
        neighborhood: &constraint_solver_core::Neighborhood,
    ) -> Result<RepairSubproblem, LnsRepairBuildFailure> {
        assemble(
            self.problem.clone(),
            self.reference_assignment.clone(),
            neighborhood.clone(),
        )
        .validate()
        .map(|validated| validated.assemble_subproblem(current_score_fixture()))
        .map_err(CandidateSelectionRepairAssemblyError::into_lns_build_failure)
    }

    fn apply_repair_assignment(
        &mut self,
        _context: constraint_solver_core::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
    }

    fn undo_repair_assignment(&mut self, _undo: Self::RepairUndo) {}
}

pub fn assemble(
    problem: CandidateSelectionProblem,
    reference_assignment: CandidateSelectionAssignment,
    scope: NeighborhoodScope,
) -> CandidateSelectionRepairAssembly {
    CandidateSelectionRepairAssembly::builder()
        .problem(problem)
        .reference_assignment(reference_assignment)
        .scope(scope)
        .mode(RepairMode::BoundedImprovement)
        .budget(CpSolveBudget::assignment_limit(32))
        .evidence(vec![RepairEvidence::domain_label(
            "fixture:scoped-candidate-repair",
        )])
        .build()
}

pub fn full_problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("diagram-placement-route-full")
        .with_item(item(LABEL, [LABEL_NORTH, LABEL_SOUTH]))
        .with_item(item(ROUTE, [ROUTE_DIRECT, ROUTE_DETOUR]))
        .with_item(item(CONTEXT, [CONTEXT_STABLE, CONTEXT_SHIFTED]))
        .with_conflict(CandidateConflict::new(
            reference(LABEL, LABEL_NORTH),
            reference(ROUTE, ROUTE_DIRECT),
        ))
        .with_conflict(CandidateConflict::new(
            reference(ROUTE, ROUTE_DETOUR),
            reference(CONTEXT, CONTEXT_STABLE),
        ))
        .with_conflict(CandidateConflict::new(
            reference(ROUTE, ROUTE_DETOUR),
            reference(LABEL, LABEL_NORTH),
        ))
        .with_cost(cost(LABEL, LABEL_NORTH, "feature:label-placement", 0))
        .with_cost(cost(LABEL, LABEL_SOUTH, "feature:label-placement", 1))
        .with_cost(cost(ROUTE, ROUTE_DIRECT, "feature:route-choice", 0))
        .with_cost(cost(ROUTE, ROUTE_DETOUR, "feature:route-choice", 2))
        .with_cost(cost(CONTEXT, CONTEXT_STABLE, "feature:context", 0))
        .with_tuple_cost(tuple_cost(
            LABEL,
            LABEL_SOUTH,
            ROUTE,
            ROUTE_DIRECT,
            "feature:label-route-pair",
            -3,
        ))
        .with_tuple_cost(tuple_cost(
            LABEL,
            LABEL_SOUTH,
            CONTEXT,
            CONTEXT_STABLE,
            "feature:label-context-pair",
            -4,
        ))
        .with_tuple_cost(tuple_cost(
            LABEL,
            LABEL_SOUTH,
            ROUTE,
            ROUTE_DETOUR,
            "feature:pruned-pair",
            -5,
        ))
}

pub fn reference_assignment() -> CandidateSelectionAssignment {
    let mut assignment = CandidateSelectionAssignment::default();
    assignment.insert(EntityId::from(LABEL), EntityId::from(LABEL_NORTH));
    assignment.insert(EntityId::from(ROUTE), EntityId::from(ROUTE_DETOUR));
    assignment.insert(EntityId::from(CONTEXT), EntityId::from(CONTEXT_STABLE));
    assignment
}

pub fn diagram_scope() -> NeighborhoodScope {
    NeighborhoodScope::new(
        "label-route-candidate-repair",
        vec![EntityId::from(LABEL), EntityId::from(ROUTE)],
    )
    .with_selector_id("selector:label-route-frozen-context")
    .with_frozen_entities(vec![EntityId::from(CONTEXT)])
    .with_dirty_regions(vec![RegionKey::from("region:label-route-corridor")])
    .with_reason("label placement and route option conflict near frozen context")
    .with_source_label("placement-options:domain-generated")
    .with_source_label("route-options:domain-generated-manhattan")
}

pub fn scoped_problem(subproblem: &RepairSubproblem) -> &CandidateSelectionProblem {
    let Some(RepairModel::CandidateSelection(problem)) = &subproblem.model else {
        panic!("expected candidate-selection repair model");
    };
    problem
}

pub fn candidate_ids(problem: &CandidateSelectionProblem, item_id: &str) -> Vec<EntityId> {
    let Some(item) = problem
        .items
        .iter()
        .find(|item| item.id.as_str() == item_id)
    else {
        panic!("expected scoped item {item_id}");
    };
    item.candidates
        .iter()
        .map(|candidate| candidate.id.clone())
        .collect()
}

pub fn item<const N: usize>(
    item: &'static str,
    candidates: [&'static str; N],
) -> CandidateSelectionItem {
    CandidateSelectionItem::new(
        item,
        candidates
            .into_iter()
            .map(CandidateSelectionCandidate::new)
            .collect(),
    )
}

fn cost(
    item: &'static str,
    candidate: &'static str,
    feature: &'static str,
    value: i64,
) -> CandidateCost {
    CandidateCost::new(
        reference(item, candidate),
        FeatureKey::from(feature),
        1,
        value,
        format!("cost for {item} {candidate}"),
    )
}

fn tuple_cost(
    left_item: &'static str,
    left_candidate: &'static str,
    right_item: &'static str,
    right_candidate: &'static str,
    feature: &'static str,
    value: i64,
) -> CandidateTupleCost {
    CandidateTupleCost::builder()
        .candidates([
            reference(left_item, left_candidate),
            reference(right_item, right_candidate),
        ])
        .feature(FeatureKey::from(feature))
        .weight(1)
        .value(value)
        .description(format!(
            "tuple cost for {left_item} {left_candidate} and {right_item} {right_candidate}"
        ))
        .sources([CandidateCostSource::new("fixture:scoped-candidate-repair")])
        .build()
}

pub fn reference(item: &'static str, candidate: &'static str) -> CandidateRef {
    CandidateRef::new(item, candidate)
}
