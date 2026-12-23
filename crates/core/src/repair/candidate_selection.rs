// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Candidate-option repair backend and assembly adapter.
//!
//! Candidate-option repair is the path for domains that can enumerate possible
//! choices for each mutable entity. A diagram domain might create one item for
//! a label, one candidate for each placement, one item for a route, and one
//! candidate for each generated path. Hard conflicts reject incompatible option
//! pairs; soft costs let a backend prefer one compatible assignment over
//! another.
//!
//! [`CandidateSelectionRepairAssembly`] is the domain-facing entry point. It
//! scopes a full option model to one neighborhood, carries frozen reference
//! choices, prunes options that conflict with frozen context, and produces typed
//! evidence. [`CandidateSelectionRepairBackend`] is the backend adapter that
//! solves the resulting scoped model.

use std::{collections::BTreeSet, num::NonZeroUsize};

#[path = "candidate_selection/assembly.rs"]
mod assembly;
#[path = "candidate_selection/compound.rs"]
mod compound;
#[path = "candidate_selection/compound_metadata.rs"]
mod compound_metadata;
#[path = "candidate_selection/error.rs"]
mod error;
#[path = "candidate_selection/pruning.rs"]
mod pruning;
#[path = "candidate_selection/scoping.rs"]
mod scoping;
#[path = "candidate_selection/validated.rs"]
mod validated;
#[path = "candidate_selection/validation.rs"]
mod validation;

use crate::{
    AdapterLimitation, BackendCapabilities, BackendEvidence, CandidateSelectionBackend,
    CandidateSelectionPoolReport, CandidateSelectionPoolRequest, CandidateSelectionProblem,
    CandidateSelectionSolution, CandidateSelectionSolveRequest, CandidateSelectionValidationError,
    CapabilityFeature, CapabilityIssue, CapabilityIssueKind, CpSolveStatus, EntityId,
    ModelSupportReport, RepairCandidateId, RepairEvidence, ValidatedCandidateModel,
};

use super::{
    RepairAssignment, RepairBackend, RepairBatch, RepairBatchBackend, RepairCandidate,
    RepairCandidates, RepairCapabilities, RepairMode, RepairModel, RepairPoolReport, RepairResult,
    RepairSource, RepairSubproblem,
    capabilities::{repair_backend_capabilities, repair_support_report},
};

pub use assembly::CandidateSelectionRepairAssembly;
pub use compound::{
    CompoundRepairCandidate, CompoundRepairDecisionGroup, CompoundRepairSelection,
    CompoundRepairSelectionBuilder,
};
pub use error::{CandidateSelectionRepairAssemblyError, CandidateSelectionRepairAssemblyErrorKind};
pub use pruning::{FrozenConflictPruning, FrozenConflictPruningEntry};
pub use validated::ValidatedCandidateSelectionRepairAssembly;
pub use validation::{
    CandidateSelectionRepairValidationContext, CandidateSelectionRepairValidationFailure,
    CandidateSelectionRepairValidator,
};

/// Repair backend adapter for exact-one candidate-selection subproblems.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CandidateSelectionRepairBackend<B> {
    backend: B,
}

impl<B> CandidateSelectionRepairBackend<B> {
    /// Creates a candidate-selection repair adapter around a backend.
    #[must_use]
    pub const fn new(backend: B) -> Self {
        Self { backend }
    }
}

impl<B: Default> Default for CandidateSelectionRepairBackend<B> {
    fn default() -> Self {
        Self {
            backend: B::default(),
        }
    }
}

impl<B: CandidateSelectionBackend> RepairBackend for CandidateSelectionRepairBackend<B> {
    fn backend_name(&self) -> &'static str {
        // Capability labels are presentation metadata; warm report identity is
        // carried by the backend slot and rendered through the caller catalog.
        crate::observability::backend_presentation_static(self.backend.backend_slot())
    }

    fn backend_slot(&self) -> constraint_solver_model::BackendSlot {
        self.backend.backend_slot()
    }

    fn capabilities(&self) -> RepairCapabilities {
        let candidate_capabilities = self.backend.capabilities();
        repair_capabilities_from_candidate(&candidate_capabilities)
    }

    fn status_families(&self) -> Vec<crate::StatusFamily> {
        let candidate_capabilities = self.backend.capabilities();
        candidate_repair_status_families(&candidate_capabilities)
    }

    fn backend_capabilities(&self) -> BackendCapabilities {
        let candidate_capabilities = self.backend.capabilities();
        let repair_capabilities = repair_capabilities_from_candidate(&candidate_capabilities);
        let modes = candidate_repair_modes(&candidate_capabilities);
        let statuses = candidate_repair_status_families(&candidate_capabilities);
        let mut capabilities = repair_backend_capabilities(
            self.backend_name(),
            self.backend.backend_slot(),
            repair_capabilities,
            candidate_capabilities.budgets,
            modes,
            statuses,
        );
        capabilities.adapter_limitations = candidate_capabilities.adapter_limitations;
        capabilities
    }

    fn support_report(&self, subproblem: &RepairSubproblem) -> ModelSupportReport {
        let mut report =
            repair_support_report(self.backend_name(), self.backend_capabilities(), subproblem);
        let Some(RepairModel::CandidateSelection(problem)) = &subproblem.model else {
            report.push_issue(CapabilityIssue::adapter_limitation(
                "candidate-selection repair requires a candidate-selection model",
                Some(CapabilityFeature::ExactOneChoices),
                AdapterLimitation::CandidateSelectionRepairModelRequired,
            ));
            return report.finalized();
        };
        if let Some(out_of_scope_item) = first_out_of_scope_candidate_item(problem, subproblem) {
            report.push_issue(CapabilityIssue::adapter_limitation(
                format!(
                    "candidate-selection repair item {out_of_scope_item} is not in the decision entity set"
                ),
                Some(CapabilityFeature::ExactOneChoices),
                AdapterLimitation::RepairItemOutsideNeighborhood,
            ));
        }
        let candidate_capabilities = self.backend.capabilities();
        for feature in problem.required_features() {
            if feature != CapabilityFeature::ExactOneChoices
                && !candidate_capabilities.supports_feature(feature)
            {
                report.push_issue(CapabilityIssue::new(
                    CapabilityIssueKind::UnsupportedFeature,
                    format!(
                        "backend {} does not support candidate-selection feature {feature:?}",
                        self.backend_name()
                    ),
                    Some(feature),
                ));
            }
        }
        report.finalized()
    }

    fn repair(&self, subproblem: &RepairSubproblem) -> RepairResult {
        let request = match candidate_solve_request(subproblem, NonZeroUsize::MIN) {
            Ok(request) => request,
            Err(error) => {
                return RepairResult::Unsupported {
                    reason: error.to_string(),
                };
            }
        };
        let report = self.backend.solve_request(request).into_report();
        match report.status() {
            CpSolveStatus::Optimal => repaired_result(
                subproblem,
                report.assignment().cloned(),
                report.score().cloned(),
                report.evidence().to_vec(),
            ),
            CpSolveStatus::Feasible => {
                if subproblem.mode == RepairMode::LocalOptimalityProof {
                    return RepairResult::Timeout;
                }
                repaired_result(
                    subproblem,
                    report.assignment().cloned(),
                    report.score().cloned(),
                    report.evidence().to_vec(),
                )
            }
            CpSolveStatus::Infeasible => RepairResult::Infeasible { core: Vec::new() },
            CpSolveStatus::Unknown => RepairResult::Timeout,
            CpSolveStatus::Unsupported { reason } => RepairResult::Unsupported { reason },
        }
    }
}

impl<B: CandidateSelectionBackend> RepairBatchBackend for CandidateSelectionRepairBackend<B> {
    fn batch_backend_name(&self) -> &'static str {
        self.backend_name()
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        self.capabilities()
    }

    fn repair_batch(&self, subproblem: &RepairSubproblem) -> RepairBatch {
        let request =
            match candidate_solve_request(subproblem, subproblem.repair_pool.max_candidates) {
                Ok(request) => request,
                Err(error) => return RepairBatch::unsupported(error.to_string()),
            };
        let report = self.backend.solve_request(request).into_pool_report();
        candidate_pool_report_to_repair_batch(self.backend.backend_slot(), subproblem, report)
    }
}

#[derive(Debug, thiserror::Error)]
enum CandidateRepairRequestError {
    #[error("candidate-selection repair requires a candidate-selection model")]
    ModelRequired,
    #[error("candidate-selection repair item {item} is not in the decision entity set")]
    ItemOutsideNeighborhood { item: EntityId },
    #[error(transparent)]
    InvalidModel(#[from] CandidateSelectionValidationError),
}

fn candidate_solve_request(
    subproblem: &RepairSubproblem,
    requested_solutions: NonZeroUsize,
) -> Result<CandidateSelectionSolveRequest, CandidateRepairRequestError> {
    let Some(RepairModel::CandidateSelection(problem)) = &subproblem.model else {
        return Err(CandidateRepairRequestError::ModelRequired);
    };
    if let Some(item) = first_out_of_scope_candidate_item(problem, subproblem) {
        return Err(CandidateRepairRequestError::ItemOutsideNeighborhood { item });
    }
    let model = ValidatedCandidateModel::new(problem)?;
    Ok(CandidateSelectionSolveRequest::builder()
        .model(model)
        .budget(subproblem.budget)
        .pool(CandidateSelectionPoolRequest::new(
            requested_solutions,
            subproblem.repair_pool.policy(),
        ))
        .build())
}

fn candidate_pool_report_to_repair_batch(
    backend_slot: constraint_solver_model::BackendSlot,
    subproblem: &RepairSubproblem,
    report: CandidateSelectionPoolReport,
) -> RepairBatch {
    let Some(RepairModel::CandidateSelection(_)) = &subproblem.model else {
        return RepairBatch::unsupported(
            "candidate-selection repair requires a candidate-selection model",
        );
    };
    let batch_evidence = candidate_pool_repair_evidence(subproblem, report.evidence().to_vec());
    match report.status() {
        CpSolveStatus::Optimal => {
            repaired_batch_from_candidate_pool(backend_slot, subproblem, report, batch_evidence)
        }
        CpSolveStatus::Feasible => {
            if subproblem.mode == RepairMode::LocalOptimalityProof {
                return RepairBatch::timeout().with_evidence(batch_evidence);
            }
            repaired_batch_from_candidate_pool(backend_slot, subproblem, report, batch_evidence)
        }
        CpSolveStatus::Infeasible => {
            RepairBatch::infeasible(Vec::new()).with_evidence(batch_evidence)
        }
        CpSolveStatus::Unknown => RepairBatch::timeout().with_evidence(batch_evidence),
        CpSolveStatus::Unsupported { reason } => {
            RepairBatch::unsupported(reason).with_evidence(batch_evidence)
        }
    }
}

fn repaired_batch_from_candidate_pool(
    backend_slot: constraint_solver_model::BackendSlot,
    subproblem: &RepairSubproblem,
    report: CandidateSelectionPoolReport,
    batch_evidence: Vec<RepairEvidence>,
) -> RepairBatch {
    let pool_status = report.pool_status();
    let requested_count = report.requested_count();
    let returned_count = report.returned_count();
    let deduplicated_count = report.deduplicated_count();
    let mut solution_iter = report.solutions().iter().cloned();
    let Some(first_solution) = solution_iter.next() else {
        return RepairBatch::unsupported(
            "candidate-selection backend returned no assignment for a feasible status",
        )
        .with_evidence(batch_evidence);
    };
    let candidates = solution_iter
        .map(|solution| repair_candidate_from_solution(backend_slot, solution, Vec::new()))
        .collect();
    let first = repair_candidate_from_solution(backend_slot, first_solution, Vec::new());
    RepairBatch::repaired_with_pool_report(
        subproblem,
        RepairCandidates::new(first, candidates),
        RepairPoolReport::new(
            pool_status.into(),
            requested_count,
            returned_count,
            deduplicated_count,
        ),
    )
    .with_evidence(batch_evidence)
}

fn candidate_pool_repair_evidence(
    subproblem: &RepairSubproblem,
    backend_evidence: Vec<BackendEvidence>,
) -> Vec<RepairEvidence> {
    candidate_repair_evidence(subproblem, backend_evidence)
}

fn repair_candidate_from_solution(
    backend_slot: constraint_solver_model::BackendSlot,
    solution: CandidateSelectionSolution,
    evidence: Vec<RepairEvidence>,
) -> RepairCandidate {
    let backend_name = crate::observability::backend_presentation(backend_slot);
    RepairCandidate::new(
        RepairCandidateId::new(format!("{backend_name}:candidate:{}", solution.rank)),
        RepairSource::new(backend_name),
        RepairAssignment::CandidateSelection(solution.assignment),
    )
    .with_repair_pool_rank(solution.rank)
    .with_score_estimate(Some(solution.score))
    .with_evidence(evidence)
}

fn repaired_result(
    subproblem: &RepairSubproblem,
    assignment: Option<crate::CandidateSelectionAssignment>,
    score: Option<crate::MultiLevelScore>,
    evidence: Vec<BackendEvidence>,
) -> RepairResult {
    let Some(selected_assignment) = assignment else {
        return RepairResult::Unsupported {
            reason: "candidate-selection backend returned no assignment for a feasible status"
                .to_owned(),
        };
    };
    RepairResult::Repaired {
        evidence: candidate_repair_evidence(subproblem, evidence),
        assignment: RepairAssignment::CandidateSelection(selected_assignment),
        score_estimate: score,
    }
}

fn repair_capabilities_from_candidate(
    candidate_capabilities: &BackendCapabilities,
) -> RepairCapabilities {
    let supports_candidate_selection =
        candidate_capabilities.supports_feature(CapabilityFeature::ExactOneChoices);
    let supports_conflicts = candidate_capabilities
        .supports_feature(CapabilityFeature::HardConstraints)
        && candidate_capabilities.supports_feature(CapabilityFeature::CandidateConflicts);
    let supports_costs = candidate_capabilities
        .supports_feature(CapabilityFeature::WeightedObjective)
        && candidate_capabilities.supports_feature(CapabilityFeature::CandidateCosts);
    let supports_tuple_costs = candidate_capabilities
        .supports_feature(CapabilityFeature::WeightedObjective)
        && candidate_capabilities.supports_feature(CapabilityFeature::CandidateTupleCosts);
    RepairCapabilities {
        candidate_selection_variables: supports_candidate_selection,
        hard_constraints: supports_conflicts,
        weighted_objective: supports_costs || supports_tuple_costs,
        candidate_tuple_costs: supports_tuple_costs,
        evidence: candidate_capabilities.supports_feature(CapabilityFeature::DeterministicEvidence),
        deterministic_limits: candidate_capabilities
            .supports_feature(CapabilityFeature::DeterministicLimits),
        ..RepairCapabilities::default()
    }
}

fn candidate_repair_modes(candidate_capabilities: &BackendCapabilities) -> Vec<CapabilityFeature> {
    let mut modes = vec![
        CapabilityFeature::RepairFeasibility,
        CapabilityFeature::RepairBoundedImprovement,
    ];
    if candidate_capabilities
        .status_families
        .contains(&crate::StatusFamily::Optimal)
    {
        modes.push(CapabilityFeature::RepairLocalOptimalityProof);
    }
    modes
}

fn candidate_repair_status_families(
    candidate_capabilities: &BackendCapabilities,
) -> Vec<crate::StatusFamily> {
    let mut statuses = Vec::new();
    for status in &candidate_capabilities.status_families {
        match status {
            crate::StatusFamily::Optimal => {
                statuses.push(crate::StatusFamily::Optimal);
                statuses.push(crate::StatusFamily::Feasible);
            }
            crate::StatusFamily::Feasible => statuses.push(crate::StatusFamily::Feasible),
            crate::StatusFamily::Infeasible => statuses.push(crate::StatusFamily::Infeasible),
            crate::StatusFamily::Unknown => statuses.push(crate::StatusFamily::Unknown),
            crate::StatusFamily::Unsupported => statuses.push(crate::StatusFamily::Unsupported),
        }
    }
    statuses.sort();
    statuses.dedup();
    statuses
}

fn first_out_of_scope_candidate_item(
    problem: &CandidateSelectionProblem,
    subproblem: &RepairSubproblem,
) -> Option<EntityId> {
    let scoped_entities: BTreeSet<_> = subproblem
        .assignment_scope_entities()
        .iter()
        .map(EntityId::as_str)
        .collect();
    problem
        .items
        .iter()
        .find(|item| !scoped_entities.contains(item.id.as_str()))
        .map(|item| item.id.clone())
}

fn candidate_repair_evidence(
    subproblem: &RepairSubproblem,
    backend_evidence: Vec<BackendEvidence>,
) -> Vec<RepairEvidence> {
    let mut evidence = vec![
        RepairEvidence::CandidateSelectionRepair {
            name: subproblem.name.clone(),
        },
        RepairEvidence::RepairMode {
            mode: subproblem.mode,
        },
    ];
    evidence.extend(subproblem.evidence.clone());
    evidence.extend(backend_evidence.into_iter().map(RepairEvidence::from));
    evidence
}
