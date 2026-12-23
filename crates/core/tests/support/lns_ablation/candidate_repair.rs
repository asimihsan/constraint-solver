// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#[path = "../normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use constraint_solver_core::{
    CandidateConflict, CandidateCost, CandidateRef, CandidateSelectionAssignment,
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionProblem,
    CandidateSelectionRepairAssembly, CpSolveBudget, EntityId, EvaluatedScore, LnsProblem,
    LnsRepairBuildFailure, Neighborhood, NeighborhoodSelector, RegionKey, RepairAssignment,
    RepairEvidence, RepairMode, RepairSubproblem, check_candidate_selection_assignment,
};

const LABEL_ALPHA: &str = "label:ablation-alpha";
const LABEL_BETA: &str = "label:ablation-beta";
const LABEL_CONTEXT: &str = "label:ablation-context";
const ALPHA_EAST: &str = "candidate:alpha-east";
const ALPHA_NORTH: &str = "candidate:alpha-north";
const BETA_WEST: &str = "candidate:beta-west";
const BETA_SOUTH: &str = "candidate:beta-south";
const CONTEXT_STABLE: &str = "candidate:context-stable";

#[derive(Clone, Debug, Eq, PartialEq)]
/// Tiny candidate-selection repair fixture for label placement.
pub struct LabelCandidateRepairProblem {
    selected: CandidateSelectionAssignment,
    scoped_checks: Vec<constraint_solver_core::AssignmentCheckReport>,
}

impl LabelCandidateRepairProblem {
    /// Creates the deterministic overlapping-label assignment.
    pub fn seeded() -> Self {
        let mut selected = CandidateSelectionAssignment::default();
        selected.insert(EntityId::from(LABEL_ALPHA), EntityId::from(ALPHA_EAST));
        selected.insert(EntityId::from(LABEL_BETA), EntityId::from(BETA_WEST));
        selected.insert(
            EntityId::from(LABEL_CONTEXT),
            EntityId::from(CONTEXT_STABLE),
        );
        Self {
            selected,
            scoped_checks: Vec::new(),
        }
    }

    fn candidate_selection_problem() -> CandidateSelectionProblem {
        CandidateSelectionProblem::new("diagram-ablation-label-repair")
            .with_item(label_item(LABEL_ALPHA, [ALPHA_EAST, ALPHA_NORTH]))
            .with_item(label_item(LABEL_BETA, [BETA_WEST, BETA_SOUTH]))
            .with_conflict(CandidateConflict::new(
                CandidateRef::new(LABEL_ALPHA, ALPHA_EAST),
                CandidateRef::new(LABEL_BETA, BETA_WEST),
            ))
            .with_cost(label_cost(LABEL_ALPHA, ALPHA_EAST, 0))
            .with_cost(label_cost(LABEL_ALPHA, ALPHA_NORTH, 2))
            .with_cost(label_cost(LABEL_BETA, BETA_WEST, 0))
            .with_cost(label_cost(LABEL_BETA, BETA_SOUTH, 3))
    }

    fn full_assignment_problem() -> CandidateSelectionProblem {
        Self::candidate_selection_problem().with_item(label_item(LABEL_CONTEXT, [CONTEXT_STABLE]))
    }

    /// Checks the final full assignment, including frozen context.
    pub fn final_check(&self) -> constraint_solver_core::AssignmentCheckReport {
        check_candidate_selection_assignment(
            &Self::full_assignment_problem(),
            &self.selected,
            "diagram-ablation-label-repair-final",
        )
    }

    /// Returns scoped checks captured while applying repair assignments.
    pub fn scoped_checks(&self) -> &[constraint_solver_core::AssignmentCheckReport] {
        &self.scoped_checks
    }

    fn score(&self) -> EvaluatedScore {
        let violations = i64::from(
            self.selected.get(LABEL_ALPHA) == Some(&EntityId::from(ALPHA_EAST))
                && self.selected.get(LABEL_BETA) == Some(&EntityId::from(BETA_WEST)),
        );
        normalized_score(violations, selected_label_cost(&self.selected))
    }

    fn push_scoped_check(&mut self, assignment: &CandidateSelectionAssignment) {
        self.scoped_checks
            .push(check_candidate_selection_assignment(
                &Self::candidate_selection_problem(),
                assignment,
                "diagram-ablation-label-repair-scoped",
            ));
    }
}

impl LnsProblem for LabelCandidateRepairProblem {
    type RepairUndo = CandidateSelectionAssignment;
    type StateSnapshot = constraint_solver_core::NoLnsStateSnapshot;

    fn fixture_name(&self) -> &str {
        "diagram-ablation-label-repair"
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        self.score()
    }

    fn build_repair_subproblem(
        &self,
        neighborhood: &Neighborhood,
    ) -> Result<RepairSubproblem, LnsRepairBuildFailure> {
        CandidateSelectionRepairAssembly::builder()
            .problem(Self::full_assignment_problem())
            .reference_assignment(self.selected.clone())
            .scope(neighborhood.clone())
            .mode(RepairMode::BoundedImprovement)
            .budget(CpSolveBudget::assignment_limit(8))
            .evidence(vec![RepairEvidence::domain_label(
                "fixture:diagram-ablation-label-repair",
            )])
            .build()
            .validate()
            .map(|validated| validated.assemble_subproblem(self.score()))
            .map_err(constraint_solver_core::CandidateSelectionRepairAssemblyError::into_lns_build_failure)
    }

    fn apply_repair_assignment(
        &mut self,
        context: constraint_solver_core::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
        let assignment = context.assignment;
        let undo = self.selected.clone();
        let RepairAssignment::CandidateSelection(repair_assignment) = assignment else {
            return undo;
        };
        self.push_scoped_check(repair_assignment);
        for (item, candidate) in &repair_assignment.choices {
            self.selected.insert(item.clone(), candidate.clone());
        }
        undo
    }

    fn undo_repair_assignment(&mut self, undo: Self::RepairUndo) {
        self.selected = undo;
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
/// Selector that emits the overlapping-label repair neighborhood once.
pub struct LabelRepairSelector {
    emitted: bool,
}

impl NeighborhoodSelector<LabelCandidateRepairProblem> for LabelRepairSelector {
    fn selector_id(&self) -> &str {
        "selector:label-candidate-repair"
    }

    fn select(
        &mut self,
        _problem: &LabelCandidateRepairProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        if self.emitted {
            return None;
        }
        self.emitted = true;
        Some(
            Neighborhood::new(
                "diagram-ablation-label-overlap",
                vec![EntityId::from(LABEL_ALPHA), EntityId::from(LABEL_BETA)],
            )
            .with_frozen_entities(vec![EntityId::from(LABEL_CONTEXT)])
            .with_dirty_regions(vec![RegionKey::from("region:label-overlap")])
            .with_source_label("diagram-label-placement-options")
            .with_reason("label candidates overlap"),
        )
    }
}

fn label_item<const N: usize>(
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

fn label_cost(item: &'static str, candidate: &'static str, cost: i64) -> CandidateCost {
    CandidateCost::new(
        CandidateRef::new(item, candidate),
        format!("label-ablation:{item}:{candidate}"),
        1,
        cost,
        format!("label repair cost for {item} {candidate}"),
    )
}

fn selected_label_cost(assignment: &CandidateSelectionAssignment) -> i64 {
    label_selected_cost(assignment, LABEL_ALPHA, ALPHA_EAST, 0)
        + label_selected_cost(assignment, LABEL_ALPHA, ALPHA_NORTH, 2)
        + label_selected_cost(assignment, LABEL_BETA, BETA_WEST, 0)
        + label_selected_cost(assignment, LABEL_BETA, BETA_SOUTH, 3)
}

fn label_selected_cost(
    assignment: &CandidateSelectionAssignment,
    item: &'static str,
    candidate: &'static str,
    cost: i64,
) -> i64 {
    if assignment.get(item) == Some(&EntityId::from(candidate)) {
        cost
    } else {
        0
    }
}
