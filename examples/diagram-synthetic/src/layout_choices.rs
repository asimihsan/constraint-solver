// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Candidate-choice proof fixtures for label, port, and clearance pressure
//! using a small, self-contained model.

use serde::{Deserialize, Serialize};

use constraint_solver_core::{
    CandidateConflict, CandidateCost, CandidateRef, CandidateSelectionAssignment,
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionProblem,
    CandidateSelectionReport, CpSolveBudget, EntityId, EvaluatedScore, FeatureKey,
    SmallCandidateSelectionBackend,
};
use constraint_solver_pumpkin_backend::PumpkinCandidateSelectionBackend;

use crate::candidate_solve::report as solve_candidate;

const LABEL_ALPHA: &str = "label:alpha";
const LABEL_BETA: &str = "label:beta";
const ALPHA_EAST: &str = "candidate:alpha-east";
const ALPHA_NORTH: &str = "candidate:alpha-north";
const BETA_WEST: &str = "candidate:beta-west";
const BETA_SOUTH: &str = "candidate:beta-south";
const PORT_EDGE_A: &str = "port:edge-a";
const PORT_EDGE_B: &str = "port:edge-b";
const PORT_EAST_0: &str = "candidate:east:0";
const PORT_EAST_1: &str = "candidate:east:1";
const PORT_SOUTH_0: &str = "candidate:south:0";
const CONTAINER_PADDING: &str = "container:main-padding";
const INSIDE_NOTE: &str = "label:inside-note";
const PADDING_8: &str = "candidate:padding:8";
const PADDING_12: &str = "candidate:padding:12";
const PADDING_16: &str = "candidate:padding:16";
const NOTE_INSIDE_TIGHT: &str = "candidate:inside-tight";
const NOTE_OUTSIDE: &str = "candidate:outside";

/// Combined backend and applied-domain evidence for expanded layout choices.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LayoutChoiceProofReport {
    /// Label-placement candidate proof.
    pub label_placement: CandidateChoiceProofReport,
    /// Port-like assignment proof.
    pub port_assignment: CandidateChoiceProofReport,
    /// Container clearance and padding proof.
    pub container_clearance: CandidateChoiceProofReport,
}

/// Backend and applied-domain evidence for one candidate-choice fixture.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CandidateChoiceProofReport {
    /// Small exhaustive backend report.
    pub small_backend: CandidateSelectionReport,
    /// Pumpkin-backed candidate-selection report.
    pub pumpkin_backend: CandidateSelectionReport,
    /// Domain score after applying the small backend assignment.
    pub small_applied_score: EvaluatedScore,
    /// Domain score after applying the Pumpkin backend assignment.
    pub pumpkin_applied_score: EvaluatedScore,
}

/// Runs all synthetic layout-choice proof fixtures.
#[must_use]
pub fn layout_choice_proof_report() -> LayoutChoiceProofReport {
    LayoutChoiceProofReport {
        label_placement: solve_fixture(label_placement_fixture()),
        port_assignment: solve_fixture(port_assignment_fixture()),
        container_clearance: solve_fixture(container_clearance_fixture()),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct CandidateChoiceFixture {
    name: &'static str,
    hard_feature: &'static str,
    soft_feature: &'static str,
    hard_description: &'static str,
    soft_description: &'static str,
    items: Vec<ChoiceItem>,
    conflicts: Vec<ChoiceConflict>,
}

impl CandidateChoiceFixture {
    fn candidate_selection_problem(&self) -> CandidateSelectionProblem {
        let mut problem = CandidateSelectionProblem::new(self.name);
        for item in &self.items {
            let candidates = item
                .candidates
                .iter()
                .map(|candidate| CandidateSelectionCandidate::new(candidate.id))
                .collect();
            problem = problem.with_item(CandidateSelectionItem::new(item.id, candidates));
        }

        for conflict in &self.conflicts {
            problem = problem.with_conflict(CandidateConflict::new(
                CandidateRef::new(conflict.left_item, conflict.left_candidate),
                CandidateRef::new(conflict.right_item, conflict.right_candidate),
            ));
        }

        for item in &self.items {
            for candidate in &item.candidates {
                problem = problem.with_cost(CandidateCost::new(
                    CandidateRef::new(item.id, candidate.id),
                    FeatureKey::new(format!(
                        "feature:{}:{}:{}",
                        self.name, item.id, candidate.id
                    )),
                    1,
                    candidate.cost,
                    format!("{} cost for {} {}", self.name, item.id, candidate.id),
                ));
            }
        }
        problem
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ChoiceItem {
    id: &'static str,
    candidates: Vec<ChoiceCandidate>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ChoiceCandidate {
    id: &'static str,
    cost: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ChoiceConflict {
    left_item: &'static str,
    left_candidate: &'static str,
    right_item: &'static str,
    right_candidate: &'static str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct CandidateChoiceDomain {
    fixture: CandidateChoiceFixture,
    selected: CandidateSelectionAssignment,
}

impl CandidateChoiceDomain {
    fn new(fixture: CandidateChoiceFixture) -> Self {
        Self {
            fixture,
            selected: CandidateSelectionAssignment::default(),
        }
    }

    fn apply_assignment(&mut self, assignment: &CandidateSelectionAssignment) {
        self.selected = assignment.clone();
    }

    fn current_score(&self) -> EvaluatedScore {
        let hard = self
            .fixture
            .conflicts
            .iter()
            .filter(|conflict| {
                self.selected_candidate(conflict.left_item) == Some(conflict.left_candidate)
                    && self.selected_candidate(conflict.right_item)
                        == Some(conflict.right_candidate)
            })
            .count();
        let soft = self
            .fixture
            .items
            .iter()
            .flat_map(|item| {
                item.candidates
                    .iter()
                    .filter(|candidate| self.selected_candidate(item.id) == Some(candidate.id))
                    .map(|candidate| candidate.cost)
            })
            .sum();

        crate::diagram_score(self.fixture.name, usize_to_i64(hard), soft)
    }

    fn selected_candidate(&self, item: &str) -> Option<&str> {
        self.selected.get(item).map(EntityId::as_str)
    }
}

fn solve_fixture(fixture: CandidateChoiceFixture) -> CandidateChoiceProofReport {
    let problem = fixture.candidate_selection_problem();
    let small_backend = solve_candidate(
        &SmallCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );
    let pumpkin_backend = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );

    let mut small_domain = CandidateChoiceDomain::new(fixture.clone());
    if let Some(assignment) = small_backend.assignment() {
        small_domain.apply_assignment(assignment);
    }
    let mut pumpkin_domain = CandidateChoiceDomain::new(fixture);
    if let Some(assignment) = pumpkin_backend.assignment() {
        pumpkin_domain.apply_assignment(assignment);
    }

    CandidateChoiceProofReport {
        small_backend,
        pumpkin_backend,
        small_applied_score: small_domain.current_score(),
        pumpkin_applied_score: pumpkin_domain.current_score(),
    }
}

fn label_placement_fixture() -> CandidateChoiceFixture {
    CandidateChoiceFixture {
        name: "diagram-label-placement-candidates",
        hard_feature: "label_candidate_overlap_conflict",
        soft_feature: "label_candidate_preference_distance",
        hard_description: "selected label candidates overlap",
        soft_description: "label candidate preference and distance cost",
        items: vec![
            ChoiceItem {
                id: LABEL_ALPHA,
                candidates: vec![
                    ChoiceCandidate {
                        id: ALPHA_EAST,
                        cost: 0,
                    },
                    ChoiceCandidate {
                        id: ALPHA_NORTH,
                        cost: 2,
                    },
                ],
            },
            ChoiceItem {
                id: LABEL_BETA,
                candidates: vec![
                    ChoiceCandidate {
                        id: BETA_WEST,
                        cost: 0,
                    },
                    ChoiceCandidate {
                        id: BETA_SOUTH,
                        cost: 3,
                    },
                ],
            },
        ],
        conflicts: vec![ChoiceConflict {
            left_item: LABEL_ALPHA,
            left_candidate: ALPHA_EAST,
            right_item: LABEL_BETA,
            right_candidate: BETA_WEST,
        }],
    }
}

fn port_assignment_fixture() -> CandidateChoiceFixture {
    CandidateChoiceFixture {
        name: "diagram-port-assignment-candidates",
        hard_feature: "port_slot_conflict",
        soft_feature: "port_assignment_preference",
        hard_description: "selected ports occupy the same side and order slot",
        soft_description: "port side and ordering preference cost",
        items: vec![
            ChoiceItem {
                id: PORT_EDGE_A,
                candidates: vec![
                    ChoiceCandidate {
                        id: PORT_EAST_0,
                        cost: 0,
                    },
                    ChoiceCandidate {
                        id: PORT_EAST_1,
                        cost: 2,
                    },
                    ChoiceCandidate {
                        id: PORT_SOUTH_0,
                        cost: 4,
                    },
                ],
            },
            ChoiceItem {
                id: PORT_EDGE_B,
                candidates: vec![
                    ChoiceCandidate {
                        id: PORT_EAST_0,
                        cost: 1,
                    },
                    ChoiceCandidate {
                        id: PORT_EAST_1,
                        cost: 0,
                    },
                    ChoiceCandidate {
                        id: PORT_SOUTH_0,
                        cost: 4,
                    },
                ],
            },
        ],
        conflicts: same_candidate_conflicts(
            PORT_EDGE_A,
            PORT_EDGE_B,
            &[PORT_EAST_0, PORT_EAST_1, PORT_SOUTH_0],
        ),
    }
}

fn container_clearance_fixture() -> CandidateChoiceFixture {
    CandidateChoiceFixture {
        name: "diagram-container-clearance-candidates",
        hard_feature: "container_clearance_conflict",
        soft_feature: "container_padding_area_pressure",
        hard_description: "selected padding and label candidate violate clearance",
        soft_description: "padding area and label displacement cost",
        items: vec![
            ChoiceItem {
                id: CONTAINER_PADDING,
                candidates: vec![
                    ChoiceCandidate {
                        id: PADDING_8,
                        cost: 0,
                    },
                    ChoiceCandidate {
                        id: PADDING_12,
                        cost: 2,
                    },
                    ChoiceCandidate {
                        id: PADDING_16,
                        cost: 6,
                    },
                ],
            },
            ChoiceItem {
                id: INSIDE_NOTE,
                candidates: vec![
                    ChoiceCandidate {
                        id: NOTE_INSIDE_TIGHT,
                        cost: 0,
                    },
                    ChoiceCandidate {
                        id: NOTE_OUTSIDE,
                        cost: 5,
                    },
                ],
            },
        ],
        conflicts: vec![ChoiceConflict {
            left_item: CONTAINER_PADDING,
            left_candidate: PADDING_8,
            right_item: INSIDE_NOTE,
            right_candidate: NOTE_INSIDE_TIGHT,
        }],
    }
}

fn same_candidate_conflicts(
    left_item: &'static str,
    right_item: &'static str,
    candidates: &[&'static str],
) -> Vec<ChoiceConflict> {
    candidates
        .iter()
        .map(|candidate| ChoiceConflict {
            left_item,
            left_candidate: candidate,
            right_item,
            right_candidate: candidate,
        })
        .collect()
}

fn usize_to_i64(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use constraint_solver_core::CandidateSelectionStatus;

    use super::*;

    #[test]
    fn layout_choice_problems_are_valid_and_small() {
        for fixture in [
            label_placement_fixture(),
            port_assignment_fixture(),
            container_clearance_fixture(),
        ] {
            let problem = fixture.candidate_selection_problem();

            assert_eq!(problem.validate(), Ok(()));
            assert!(problem.items.len() <= 2);
            assert!(problem.items.iter().all(|item| item.candidates.len() <= 3));
        }
    }

    #[test]
    fn label_placement_matches_small_and_pumpkin_backends() {
        let report = solve_fixture(label_placement_fixture());

        assert_expected_choice_report(&report, 2);
        assert_selected(&report, LABEL_ALPHA, ALPHA_NORTH);
        assert_selected(&report, LABEL_BETA, BETA_WEST);
    }

    #[test]
    fn port_assignment_matches_small_and_pumpkin_backends() {
        let report = solve_fixture(port_assignment_fixture());

        assert_expected_choice_report(&report, 0);
        assert_selected(&report, PORT_EDGE_A, PORT_EAST_0);
        assert_selected(&report, PORT_EDGE_B, PORT_EAST_1);
    }

    #[test]
    fn container_clearance_matches_small_and_pumpkin_backends() {
        let report = solve_fixture(container_clearance_fixture());

        assert_expected_choice_report(&report, 2);
        assert_selected(&report, CONTAINER_PADDING, PADDING_12);
        assert_selected(&report, INSIDE_NOTE, NOTE_INSIDE_TIGHT);
    }

    #[test]
    fn layout_choice_report_includes_all_expanded_fixtures() {
        let report = layout_choice_proof_report();

        assert_eq!(
            report.label_placement.small_applied_score.score.values(),
            &[0, 2]
        );
        assert_selected(&report.label_placement, LABEL_ALPHA, ALPHA_NORTH);
        assert_selected(&report.label_placement, LABEL_BETA, BETA_WEST);
        assert_eq!(
            report.port_assignment.small_applied_score.score.values(),
            &[0, 0]
        );
        assert_selected(&report.port_assignment, PORT_EDGE_A, PORT_EAST_0);
        assert_selected(&report.port_assignment, PORT_EDGE_B, PORT_EAST_1);
        assert_eq!(
            report
                .container_clearance
                .small_applied_score
                .score
                .values(),
            &[0, 2]
        );
        assert_selected(&report.container_clearance, CONTAINER_PADDING, PADDING_12);
        assert_selected(&report.container_clearance, INSIDE_NOTE, NOTE_INSIDE_TIGHT);
    }

    fn assert_expected_choice_report(report: &CandidateChoiceProofReport, expected_soft: i64) {
        assert_eq!(
            report.small_backend.status(),
            CandidateSelectionStatus::Optimal
        );
        assert_eq!(
            report.pumpkin_backend.status(),
            CandidateSelectionStatus::Optimal
        );
        assert_eq!(
            report.pumpkin_backend.assignment(),
            report.small_backend.assignment()
        );
        assert_eq!(report.pumpkin_backend.score(), report.small_backend.score());
        assert_eq!(report.small_applied_score, report.pumpkin_applied_score);
        assert_eq!(
            report.small_applied_score.score.values(),
            &[0, expected_soft]
        );
        assert_eq!(
            report
                .small_backend
                .score()
                .map(constraint_solver_core::MultiLevelScore::values),
            Some(&[0, expected_soft][..])
        );
    }

    fn assert_selected(report: &CandidateChoiceProofReport, item: &str, candidate: &str) {
        let Some(assignment) = report.small_backend.assignment() else {
            panic!("small backend should select a candidate assignment");
        };

        assert_eq!(assignment.get(item), Some(&EntityId::from(candidate)));
    }
}
