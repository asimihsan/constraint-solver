// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! CP-backed LNS repair proof over label-placement candidates.

use serde::{Deserialize, Serialize};
use std::time::Duration;

use constraint_solver_core::{
    AssignmentCheckReport, CandidateConflict, CandidateCost, CandidateRef,
    CandidateSelectionAssignment, CandidateSelectionBackend, CandidateSelectionCandidate,
    CandidateSelectionItem, CandidateSelectionProblem, CandidateSelectionRepairAssembly,
    CandidateSelectionRepairBackend, CpSolveBudget, EntityId, EvaluatedScore, FeatureKey,
    LnsOptions, LnsProblem, LnsRepairBuildFailure, LnsReport, LnsRunError, Neighborhood,
    NeighborhoodSelector, RegionKey, RepairAssignment, RepairEvidence, RepairMode,
    RepairSubproblem, SmallCandidateSelectionBackend, check_candidate_selection_assignment,
    run_lns,
};
use constraint_solver_pumpkin_backend::PumpkinCandidateSelectionBackend;

const LABEL_ALPHA: &str = "label:repair-alpha";
const LABEL_BETA: &str = "label:repair-beta";
const LABEL_CONTEXT: &str = "label:repair-context";
const ALPHA_EAST: &str = "candidate:alpha-east";
const ALPHA_NORTH: &str = "candidate:alpha-north";
const BETA_WEST: &str = "candidate:beta-west";
const BETA_SOUTH: &str = "candidate:beta-south";
const CONTEXT_STABLE: &str = "candidate:context-stable";

const ALPHA_CANDIDATES: [LabelCandidate; 2] = [
    LabelCandidate::new(ALPHA_EAST, 0),
    LabelCandidate::new(ALPHA_NORTH, 2),
];
const BETA_CANDIDATES: [LabelCandidate; 2] = [
    LabelCandidate::new(BETA_WEST, 0),
    LabelCandidate::new(BETA_SOUTH, 3),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct LabelCandidate {
    id: &'static str,
    cost: i64,
}

impl LabelCandidate {
    const fn new(id: &'static str, cost: i64) -> Self {
        Self { id, cost }
    }
}

/// Combined CP-backed repair evidence for the diagram synthetic fixture.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CpRepairProofReport {
    /// LNS report using the small candidate-selection backend through repair.
    pub small_backend: LnsReport,
    /// LNS report using the Pumpkin candidate-selection backend through repair.
    pub pumpkin_backend: LnsReport,
    /// Independent checker reports for raw small-backend scoped repair outputs.
    pub small_scoped_repair_assignment_checks: Vec<AssignmentCheckReport>,
    /// Final domain assignment after small-backend repair.
    pub small_final_assignment: CandidateSelectionAssignment,
    /// Independent checker report for the full small-backend domain state.
    pub small_final_assignment_check: AssignmentCheckReport,
    /// Independent checker reports for raw Pumpkin-backed scoped repair outputs.
    pub pumpkin_scoped_repair_assignment_checks: Vec<AssignmentCheckReport>,
    /// Final domain assignment after Pumpkin-backed repair.
    pub pumpkin_final_assignment: CandidateSelectionAssignment,
    /// Independent checker report for the full Pumpkin-backed domain state.
    pub pumpkin_final_assignment_check: AssignmentCheckReport,
}

/// Runs the CP-backed LNS label-placement repair proof fixture.
pub fn cp_repair_proof_report() -> Result<CpRepairProofReport, Box<LnsRunError>> {
    let small = run_label_repair(
        SmallCandidateSelectionBackend,
        CpSolveBudget::assignment_limit(16),
    )?;
    let pumpkin = run_label_repair(
        PumpkinCandidateSelectionBackend,
        CpSolveBudget::time_limit(Duration::from_secs(1)),
    )?;
    let repair_problem = LabelRepairProblem::full_assignment_problem();
    let small_final_assignment_check = check_candidate_selection_assignment(
        &repair_problem,
        &small.final_assignment,
        "diagram-cp-repair-small",
    );
    let pumpkin_final_assignment_check = check_candidate_selection_assignment(
        &repair_problem,
        &pumpkin.final_assignment,
        "diagram-cp-repair-pumpkin",
    );

    Ok(CpRepairProofReport {
        small_backend: small.report,
        pumpkin_backend: pumpkin.report,
        small_scoped_repair_assignment_checks: small.scoped_repair_assignment_checks,
        small_final_assignment: small.final_assignment,
        small_final_assignment_check,
        pumpkin_scoped_repair_assignment_checks: pumpkin.scoped_repair_assignment_checks,
        pumpkin_final_assignment: pumpkin.final_assignment,
        pumpkin_final_assignment_check,
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct LabelRepairRun {
    report: LnsReport,
    final_assignment: CandidateSelectionAssignment,
    scoped_repair_assignment_checks: Vec<AssignmentCheckReport>,
}

fn run_label_repair<B>(
    backend: B,
    budget: CpSolveBudget,
) -> Result<LabelRepairRun, Box<LnsRunError>>
where
    B: CandidateSelectionBackend,
{
    let mut problem = LabelRepairProblem::seeded(budget);
    let mut selector = LabelOverlapSelector::default();
    let repair_backend = CandidateSelectionRepairBackend::new(backend);
    let report = run_lns(
        &mut problem,
        &mut selector,
        &repair_backend,
        LnsOptions::synthetic(61, 1).with_violation_limit(3),
    )
    .map_err(Box::new)?;
    Ok(LabelRepairRun {
        report,
        final_assignment: problem.selected,
        scoped_repair_assignment_checks: problem.scoped_repair_assignment_checks,
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "the sibling domain-oracle module reuses this real fixture state"
)]
pub(crate) struct LabelRepairProblem {
    selected: CandidateSelectionAssignment,
    budget: CpSolveBudget,
    scoped_repair_assignment_checks: Vec<AssignmentCheckReport>,
}

impl LabelRepairProblem {
    pub(crate) fn seeded(budget: CpSolveBudget) -> Self {
        let mut selected = CandidateSelectionAssignment::default();
        selected.insert(EntityId::from(LABEL_ALPHA), EntityId::from(ALPHA_EAST));
        selected.insert(EntityId::from(LABEL_BETA), EntityId::from(BETA_WEST));
        selected.insert(
            EntityId::from(LABEL_CONTEXT),
            EntityId::from(CONTEXT_STABLE),
        );
        Self {
            selected,
            budget,
            scoped_repair_assignment_checks: Vec::new(),
        }
    }

    fn candidate_selection_problem() -> CandidateSelectionProblem {
        let problem = with_label_choices(
            CandidateSelectionProblem::new("diagram-label-cp-repair"),
            LABEL_ALPHA,
            &ALPHA_CANDIDATES,
        );
        with_label_choices(problem, LABEL_BETA, &BETA_CANDIDATES).with_conflict(
            CandidateConflict::new(
                CandidateRef::new(LABEL_ALPHA, ALPHA_EAST),
                CandidateRef::new(LABEL_BETA, BETA_WEST),
            ),
        )
    }

    pub(crate) fn full_assignment_problem() -> CandidateSelectionProblem {
        Self::candidate_selection_problem().with_item(CandidateSelectionItem::new(
            LABEL_CONTEXT,
            vec![CandidateSelectionCandidate::new(CONTEXT_STABLE)],
        ))
    }

    fn hard_conflicts(&self) -> i64 {
        i64::from(
            self.selected.get(LABEL_ALPHA) == Some(&EntityId::from(ALPHA_EAST))
                && self.selected.get(LABEL_BETA) == Some(&EntityId::from(BETA_WEST)),
        )
    }

    fn selected_cost(&self) -> i64 {
        selected_label_cost(&self.selected, LABEL_ALPHA, &ALPHA_CANDIDATES)
            + selected_label_cost(&self.selected, LABEL_BETA, &BETA_CANDIDATES)
    }

    pub(crate) fn score(&self) -> EvaluatedScore {
        crate::diagram_score("label-repair", self.hard_conflicts(), self.selected_cost())
    }

    pub(crate) const fn assignment(&self) -> &CandidateSelectionAssignment {
        &self.selected
    }

    pub(crate) fn apply_checked_assignment(&mut self, assignment: CandidateSelectionAssignment) {
        self.selected = assignment;
    }

    fn push_scoped_repair_assignment_check(&mut self, assignment: &CandidateSelectionAssignment) {
        let check = check_candidate_selection_assignment(
            &Self::candidate_selection_problem(),
            assignment,
            format!(
                "diagram-cp-repair-scoped-{}",
                self.scoped_repair_assignment_checks.len() + 1
            ),
        );
        self.scoped_repair_assignment_checks.push(check);
    }
}

impl LnsProblem for LabelRepairProblem {
    type RepairUndo = CandidateSelectionAssignment;
    type StateSnapshot = constraint_solver_core::NoLnsStateSnapshot;

    fn fixture_name(&self) -> &str {
        "diagram-label-cp-repair"
    }

    fn current_score(&self) -> EvaluatedScore {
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
            .budget(self.budget)
            .evidence(vec![RepairEvidence::domain_label(
                "fixture:diagram-label-cp-repair",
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
        self.push_scoped_repair_assignment_check(repair_assignment);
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
struct LabelOverlapSelector {
    emitted: bool,
}

impl NeighborhoodSelector<LabelRepairProblem> for LabelOverlapSelector {
    fn select(
        &mut self,
        _problem: &LabelRepairProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        if self.emitted {
            return None;
        }
        self.emitted = true;
        Some(
            Neighborhood::new(
                "diagram-label-overlap-repair",
                vec![EntityId::from(LABEL_ALPHA), EntityId::from(LABEL_BETA)],
            )
            .with_frozen_entities(vec![EntityId::from(LABEL_CONTEXT)])
            .with_dirty_regions(vec![RegionKey::from("region:label-overlap")])
            .with_source_label("diagram-label-placement-options")
            .with_reason("overlapping label candidates are the top conflict"),
        )
    }
}

fn with_label_choices(
    problem: CandidateSelectionProblem,
    item: &'static str,
    candidates: &[LabelCandidate],
) -> CandidateSelectionProblem {
    candidates.iter().fold(
        problem.with_item(label_item(item, candidates)),
        |current_problem, candidate| current_problem.with_cost(label_cost(item, candidate)),
    )
}

fn label_item(item: &'static str, candidates: &[LabelCandidate]) -> CandidateSelectionItem {
    CandidateSelectionItem::new(
        item,
        candidates
            .iter()
            .map(|candidate| CandidateSelectionCandidate::new(candidate.id))
            .collect(),
    )
}

fn label_cost(item: &'static str, candidate: &LabelCandidate) -> CandidateCost {
    CandidateCost::new(
        CandidateRef::new(item, candidate.id),
        FeatureKey::new(format!("feature:label-repair:{item}:{}", candidate.id)),
        1,
        candidate.cost,
        format!("label repair cost for {item} {}", candidate.id),
    )
}

fn selected_label_cost(
    assignment: &CandidateSelectionAssignment,
    item: &'static str,
    candidates: &[LabelCandidate],
) -> i64 {
    candidates
        .iter()
        .filter(|candidate| assignment.get(item) == Some(&EntityId::from(candidate.id)))
        .map(|candidate| candidate.cost)
        .sum()
}

#[cfg(test)]
mod tests {
    use constraint_solver_core::LnsRepairStatus;

    use super::*;

    #[test]
    fn cp_repair_improves_label_overlap_with_small_and_pumpkin_backends() {
        let report = cp_repair_proof_report()
            .unwrap_or_else(|error| panic!("CP repair proof should run: {error}"));

        assert_repaired_report(&report.small_backend);
        assert_repaired_report(&report.pumpkin_backend);
        assert_valid_checks(&report.small_scoped_repair_assignment_checks);
        assert_valid_checks(&report.pumpkin_scoped_repair_assignment_checks);
        assert!(
            report.small_final_assignment_check.valid,
            "checker failures: {:?}",
            report.small_final_assignment_check.failures
        );
        assert!(
            report.pumpkin_final_assignment_check.valid,
            "checker failures: {:?}",
            report.pumpkin_final_assignment_check.failures
        );
        assert_eq!(
            report.small_final_assignment,
            report.pumpkin_final_assignment
        );
        assert_eq!(
            report.small_final_assignment.get(LABEL_ALPHA),
            Some(&EntityId::from(ALPHA_NORTH))
        );
        assert_eq!(
            report.small_final_assignment.get(LABEL_BETA),
            Some(&EntityId::from(BETA_WEST))
        );
        assert_eq!(
            report.small_final_assignment.get(LABEL_CONTEXT),
            Some(&EntityId::from(CONTEXT_STABLE))
        );
    }

    fn assert_valid_checks(checks: &[AssignmentCheckReport]) {
        assert!(
            !checks.is_empty(),
            "expected scoped repair checker evidence"
        );
        for check in checks {
            assert!(check.valid, "checker failures: {:?}", check.failures);
        }
    }

    fn assert_repaired_report(report: &LnsReport) {
        assert_eq!(report.fixture, "diagram-label-cp-repair");
        assert_eq!(report.seed_score.score.values(), &[1, 0]);
        assert_eq!(report.returned_score.score.values(), &[0, 2]);
        assert_eq!(report.accepted_count, 1);
        assert_eq!(report.rejected_count, 0);
        assert_eq!(report.iterations.len(), 1);
        assert!(matches!(
            report.iterations[0].repair_status,
            LnsRepairStatus::Built {
                outcome: constraint_solver_core::LnsBuiltRepairStatus::Repaired,
                ..
            }
        ));
        assert!(report.iterations[0].accepted);
        assert!(report.iterations[0].repair_score_estimate.is_some());
        assert_eq!(
            report.iterations[0].neighborhood.free_entities,
            vec![EntityId::from(LABEL_ALPHA), EntityId::from(LABEL_BETA)]
        );
        assert_eq!(
            report.iterations[0].neighborhood.frozen_entities,
            vec![EntityId::from(LABEL_CONTEXT)]
        );
        assert!(
            report.iterations[0]
                .backend_evidence
                .iter()
                .any(|evidence| {
                    *evidence == RepairEvidence::domain_label("fixture:diagram-label-cp-repair")
                })
        );
    }
}
