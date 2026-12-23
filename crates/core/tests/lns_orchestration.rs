// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS orchestration contract tests.

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use constraint_solver_core::{
    CpAssignment, EntityId, LnsBuiltRepairStatus, LnsOptions, LnsProblem, LnsRepairStatus,
    MultiLevelScore, Neighborhood, NeighborhoodFeedback, NeighborhoodOutcomeKind,
    NeighborhoodSelector, OperatorCreditAssignment, RegionKey, RepairAssignment, RepairEvidence,
    SearchOutcome, StopReason, ViolationKey, ViolationSummary,
    repair::{
        RepairBackend, RepairBackendBatchAdapter, RepairCapabilities, RepairResult,
        RepairSubproblem,
    },
    run_lns,
};

const FOCUS: &str = "entity:focus";
const FROZEN: &str = "entity:frozen";

#[path = "support/lns_orchestration_scope.rs"]
mod lns_orchestration_scope;
#[path = "support/lns_orchestration_status.rs"]
mod lns_orchestration_status;

#[derive(Clone, Debug, Eq, PartialEq)]
struct ToyLnsProblem {
    focus: i64,
    frozen: i64,
    narrow_scope: bool,
}

impl ToyLnsProblem {
    const fn new(focus: i64) -> Self {
        Self {
            focus,
            frozen: 7,
            narrow_scope: false,
        }
    }

    const fn with_narrow_scope(mut self) -> Self {
        self.narrow_scope = true;
        self
    }
}

struct ToyUndo {
    focus: i64,
    frozen: i64,
}

impl LnsProblem for ToyLnsProblem {
    type RepairUndo = ToyUndo;
    type StateSnapshot = constraint_solver_core::NoLnsStateSnapshot;

    fn fixture_name(&self) -> &str {
        "toy-lns"
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        normalized_score(self.focus.abs(), 0)
    }

    fn build_repair_subproblem(
        &self,
        neighborhood: &Neighborhood,
    ) -> Result<RepairSubproblem, constraint_solver_core::LnsRepairBuildFailure> {
        let free_entities = if self.narrow_scope {
            vec![EntityId::from(FOCUS)]
        } else {
            neighborhood.free_entities.clone()
        };
        Ok(RepairSubproblem::new(
            neighborhood.name.clone(),
            free_entities,
            self.current_score(),
        )
        .with_frozen_entities(neighborhood.frozen_entities.clone()))
    }

    fn apply_repair_assignment(
        &mut self,
        context: constraint_solver_core::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
        let assignment = context.assignment;
        let undo = ToyUndo {
            focus: self.focus,
            frozen: self.frozen,
        };
        let RepairAssignment::FiniteDomain(repair_assignment) = assignment else {
            return undo;
        };
        if let Some(value) = repair_assignment.get(FOCUS) {
            self.focus = value;
        }
        if let Some(value) = repair_assignment.get(FROZEN) {
            self.frozen = value;
        }
        undo
    }

    fn undo_repair_assignment(&mut self, undo: Self::RepairUndo) {
        self.focus = undo.focus;
        self.frozen = undo.frozen;
    }

    fn top_violations(&self, limit: usize) -> Vec<ViolationSummary> {
        let mut violations = Vec::new();
        if self.focus != 0 {
            violations.push(ViolationSummary::new(
                ViolationKey::from("focus-not-zero"),
                self.focus.abs(),
                "focus value is not zero",
            ));
        }
        violations.truncate(limit);
        violations
    }
}

struct SingleNeighborhoodSelector {
    emitted: bool,
}

impl NeighborhoodSelector<ToyLnsProblem> for SingleNeighborhoodSelector {
    fn select(
        &mut self,
        _problem: &ToyLnsProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        if self.emitted {
            return None;
        }
        self.emitted = true;
        Some(
            Neighborhood::new("toy-neighborhood", vec![EntityId::from(FOCUS)])
                .with_frozen_entities(vec![EntityId::from(FROZEN)])
                .with_dirty_regions(vec![RegionKey::from("toy-region")])
                .with_reason("focus carries the top violation"),
        )
    }
}

/// Emits a neighborhood on every iteration, so the run ends on its budget
/// rather than on selector exhaustion.
struct EveryIterationNeighborhoodSelector;

impl NeighborhoodSelector<ToyLnsProblem> for EveryIterationNeighborhoodSelector {
    fn select(
        &mut self,
        _problem: &ToyLnsProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        Some(
            Neighborhood::new("toy-neighborhood", vec![EntityId::from(FOCUS)])
                .with_frozen_entities(vec![EntityId::from(FROZEN)])
                .with_dirty_regions(vec![RegionKey::from("toy-region")])
                .with_reason("focus carries the top violation"),
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum ScriptedRepair {
    Assignment {
        focus: i64,
        estimate: MultiLevelScore,
    },
    AssignmentWithFrozen {
        focus: i64,
        frozen: i64,
        estimate: MultiLevelScore,
    },
    Unsupported,
    Timeout,
    Infeasible,
}

impl RepairBackend for ScriptedRepair {
    fn backend_slot(&self) -> constraint_solver_model::BackendSlot {
        constraint_solver_model::BackendSlot::new(20)
    }
    fn backend_name(&self) -> &'static str {
        "scripted"
    }

    fn capabilities(&self) -> RepairCapabilities {
        RepairCapabilities {
            finite_domain_variables: true,
            hard_constraints: true,
            weighted_objective: true,
            evidence: true,
            deterministic_limits: true,
            ..RepairCapabilities::default()
        }
    }

    fn repair(&self, subproblem: &RepairSubproblem) -> RepairResult {
        match self {
            Self::Assignment { focus, estimate } => {
                let mut assignment = CpAssignment::default();
                for entity in &subproblem.free_entities {
                    assignment.insert(entity.clone(), *focus);
                }
                RepairResult::Repaired {
                    evidence: vec![RepairEvidence::backend_diagnostic(format!(
                        "scripted:{}",
                        subproblem.name
                    ))],
                    assignment: RepairAssignment::FiniteDomain(assignment),
                    score_estimate: Some(estimate.clone()),
                }
            }
            Self::AssignmentWithFrozen {
                focus,
                frozen,
                estimate,
            } => {
                let mut assignment = CpAssignment::default();
                for entity in &subproblem.free_entities {
                    assignment.insert(entity.clone(), *focus);
                }
                assignment.insert(EntityId::from(FROZEN), *frozen);
                RepairResult::Repaired {
                    evidence: vec![RepairEvidence::backend_diagnostic(format!(
                        "scripted:{}",
                        subproblem.name
                    ))],
                    assignment: RepairAssignment::FiniteDomain(assignment),
                    score_estimate: Some(estimate.clone()),
                }
            }
            Self::Unsupported => RepairResult::Unsupported {
                reason: "scripted unsupported".to_owned(),
            },
            Self::Timeout => RepairResult::Timeout,
            Self::Infeasible => RepairResult::Infeasible {
                core: vec![ViolationKey::from("scripted-core")],
            },
        }
    }
}

fn assert_scripted_diagnostic(evidence: &[RepairEvidence]) {
    assert!(
        evidence.contains(&RepairEvidence::backend_diagnostic(
            "scripted:toy-neighborhood"
        )),
        "scripted repair backend evidence should be retained in LNS iteration evidence"
    );
}

#[test]
fn lns_rejects_and_undoes_non_improving_repair() {
    let mut problem = ToyLnsProblem::new(2);
    let mut selector = SingleNeighborhoodSelector { emitted: false };
    let backend = ScriptedRepair::Assignment {
        focus: 3,
        estimate: normalized_score(0, 0).score,
    };

    let report = run_lns(
        &mut problem,
        &mut selector,
        &RepairBackendBatchAdapter::new(&backend),
        LnsOptions::synthetic(11, 1),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus, 2);
    assert_eq!(problem.frozen, 7);
    assert_eq!(report.accepted_count, 0);
    assert_eq!(report.rejected_count, 1);
    assert_eq!(report.returned_score.score.values()[0], 2);
    assert_eq!(
        report.iterations[0]
            .post_apply_score
            .as_ref()
            .map(|score| score.score.values()[0]),
        Some(3)
    );
    assert!(!report.iterations[0].accepted);
}

struct SequentialNeighborhoodSelector {
    names: Vec<&'static str>,
    next_index: usize,
}

impl SequentialNeighborhoodSelector {
    const fn new(names: Vec<&'static str>) -> Self {
        Self {
            names,
            next_index: 0,
        }
    }
}

impl NeighborhoodSelector<ToyLnsProblem> for SequentialNeighborhoodSelector {
    fn select(
        &mut self,
        _problem: &ToyLnsProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        let name = *self.names.get(self.next_index)?;
        self.next_index += 1;
        Some(
            Neighborhood::new(name, vec![EntityId::from(FOCUS)])
                .with_frozen_entities(vec![EntityId::from(FROZEN)])
                .with_dirty_regions(vec![RegionKey::from("toy-region")])
                .with_reason("sequence-driven LNS retry"),
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum FirstAttempt {
    RejectedRepair,
    Infeasible,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RepairByNeighborhood {
    first_attempt: FirstAttempt,
}

impl RepairBackend for RepairByNeighborhood {
    fn backend_slot(&self) -> constraint_solver_model::BackendSlot {
        constraint_solver_model::BackendSlot::new(21)
    }
    fn backend_name(&self) -> &'static str {
        "by-neighborhood"
    }

    fn capabilities(&self) -> RepairCapabilities {
        RepairCapabilities {
            finite_domain_variables: true,
            hard_constraints: true,
            weighted_objective: true,
            evidence: true,
            deterministic_limits: true,
            ..RepairCapabilities::default()
        }
    }

    fn repair(&self, subproblem: &RepairSubproblem) -> RepairResult {
        if subproblem.name == "wide-neighborhood" {
            let mut assignment = CpAssignment::default();
            assignment.insert(EntityId::from(FOCUS), 0);
            return RepairResult::Repaired {
                evidence: vec![RepairEvidence::backend_diagnostic(format!(
                    "by-neighborhood:{}",
                    subproblem.name
                ))],
                assignment: RepairAssignment::FiniteDomain(assignment),
                score_estimate: Some(normalized_score(0, 0).score),
            };
        }

        match self.first_attempt {
            FirstAttempt::RejectedRepair => {
                let mut assignment = CpAssignment::default();
                assignment.insert(EntityId::from(FOCUS), 3);
                RepairResult::Repaired {
                    evidence: vec![RepairEvidence::backend_diagnostic(format!(
                        "by-neighborhood:{}",
                        subproblem.name
                    ))],
                    assignment: RepairAssignment::FiniteDomain(assignment),
                    score_estimate: Some(normalized_score(0, 0).score),
                }
            }
            FirstAttempt::Infeasible => RepairResult::Infeasible {
                core: vec![ViolationKey::from("small-neighborhood-core")],
            },
        }
    }
}

#[test]
fn lns_continues_after_rejected_repair() {
    let mut problem = ToyLnsProblem::new(2);
    let mut selector =
        SequentialNeighborhoodSelector::new(vec!["small-neighborhood", "wide-neighborhood"]);
    let backend = RepairByNeighborhood {
        first_attempt: FirstAttempt::RejectedRepair,
    };

    let report = run_lns(
        &mut problem,
        &mut selector,
        &RepairBackendBatchAdapter::new(&backend),
        LnsOptions::synthetic(11, 2),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus, 0);
    assert_eq!(problem.frozen, 7);
    assert_eq!(report.iterations.len(), 2);
    assert_eq!(report.accepted_count, 1);
    assert_eq!(report.rejected_count, 1);
    assert!(!report.iterations[0].accepted);
    assert!(report.iterations[1].accepted);
    assert_eq!(report.returned_score.score.values()[0], 0);
}

#[test]
fn lns_continues_after_infeasible_repair() {
    let mut problem = ToyLnsProblem::new(2);
    let mut selector =
        SequentialNeighborhoodSelector::new(vec!["small-neighborhood", "wide-neighborhood"]);
    let backend = RepairByNeighborhood {
        first_attempt: FirstAttempt::Infeasible,
    };

    let report = run_lns(
        &mut problem,
        &mut selector,
        &RepairBackendBatchAdapter::new(&backend),
        LnsOptions::synthetic(11, 2),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus, 0);
    assert_eq!(report.iterations.len(), 2);
    assert_eq!(report.accepted_count, 1);
    assert_eq!(report.rejected_count, 0);
    assert_eq!(
        report.iterations[0].repair_status.built_outcome(),
        Some(&LnsBuiltRepairStatus::Infeasible {
            core: vec![ViolationKey::from("small-neighborhood-core")],
        })
    );
    assert!(report.iterations[1].accepted);
    assert_eq!(report.returned_score.score.values()[0], 0);
}

#[expect(
    clippy::expect_used,
    reason = "the preceding repaired-status assertion proves this test fixture has a scope"
)]
fn assert_repaired_iteration_scope(iteration: &constraint_solver_core::LnsIterationReport) {
    assert!(
        matches!(
            iteration.repair_status,
            LnsRepairStatus::Built {
                outcome: LnsBuiltRepairStatus::Repaired,
                ..
            }
        ),
        "iteration should report a built, repaired outcome"
    );
    let scope = iteration
        .repair_status
        .scope()
        .expect("repaired iteration should retain validated scope");
    assert_eq!(
        scope.free_entities(),
        &[EntityId::from(FOCUS)],
        "validated scope should retain the free entity"
    );
    assert_eq!(
        scope.decision_entities(),
        &[EntityId::from(FOCUS)],
        "validated scope should retain the decision entity"
    );
    assert_eq!(
        scope.frozen_entities(),
        &[EntityId::from(FROZEN)],
        "validated scope should retain the frozen entity"
    );
}
