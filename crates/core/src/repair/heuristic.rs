// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Small deterministic repair backend for proof fixtures.

use crate::{
    BackendCapabilities, BudgetKind, CapabilityFeature, CpAssignment, RepairEvidence, StatusFamily,
};

use super::{
    RepairAssignment, RepairBackend, RepairBatch, RepairBatchBackend, RepairCapabilities,
    RepairMode, RepairModel, RepairResult, RepairSubproblem,
    capabilities::repair_backend_capabilities,
};

/// Deterministic in-process repair backend for small toy subproblems.
#[derive(Clone, Debug, Default)]
pub struct HeuristicRepairBackend;

impl RepairBackend for HeuristicRepairBackend {
    fn backend_name(&self) -> &'static str {
        "heuristic-repair"
    }

    fn backend_slot(&self) -> constraint_solver_model::BackendSlot {
        constraint_solver_model::BackendSlot::new(4)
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

    fn status_families(&self) -> Vec<StatusFamily> {
        vec![StatusFamily::Feasible, StatusFamily::Unsupported]
    }

    fn backend_capabilities(&self) -> BackendCapabilities {
        repair_backend_capabilities(
            self.backend_name(),
            constraint_solver_model::BackendSlot::new(4),
            self.capabilities(),
            [BudgetKind::Unbounded, BudgetKind::AssignmentLimit],
            [
                CapabilityFeature::RepairFeasibility,
                CapabilityFeature::RepairBoundedImprovement,
            ],
            self.status_families(),
        )
    }

    fn repair(&self, subproblem: &RepairSubproblem) -> RepairResult {
        if subproblem.mode == RepairMode::LocalOptimalityProof {
            return RepairResult::Unsupported {
                reason: "heuristic-repair does not support local optimality proof".to_owned(),
            };
        }
        if matches!(subproblem.model, Some(RepairModel::CandidateSelection(_))) {
            return RepairResult::Unsupported {
                reason: "heuristic-repair does not support candidate-selection repair models"
                    .to_owned(),
            };
        }
        if subproblem.free_entities.is_empty() {
            return RepairResult::Unsupported {
                reason: "subproblem has no entities".to_owned(),
            };
        }

        let score_estimate = subproblem.current_score.score.clone();
        let mut assignment = CpAssignment::default();
        for entity in &subproblem.free_entities {
            assignment.insert(entity.clone(), 0);
        }
        RepairResult::Repaired {
            evidence: vec![RepairEvidence::HeuristicRepair {
                name: subproblem.name.clone(),
            }],
            assignment: RepairAssignment::FiniteDomain(assignment),
            score_estimate: Some(score_estimate),
        }
    }
}

impl RepairBatchBackend for HeuristicRepairBackend {
    fn batch_backend_name(&self) -> &'static str {
        self.backend_name()
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        self.capabilities()
    }

    fn repair_batch(&self, subproblem: &RepairSubproblem) -> RepairBatch {
        RepairBatch::from_repair_result(self.backend_name(), subproblem, self.repair(subproblem))
    }
}
