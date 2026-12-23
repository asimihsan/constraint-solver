// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Thin model-first solve workflow.
//!
//! This module orchestrates the public model layer, lowering, capability
//! preflight, and existing backend traits. It does not replace direct
//! [`crate::ConstraintBackend`] or [`crate::CandidateSelectionBackend`] usage.

#[path = "solve_report.rs"]
mod report;

use crate::{
    BackendTarget, CandidateSelectionAssignment, CandidateSelectionBackend,
    CandidateSelectionSolveRequest, CapabilityIssue, CapabilityIssueKind, ConstraintBackend,
    CpAssignment, CpSolveBudget, CpSolveStatus, LoweringTarget, ModelDiagnostic, ModelEntityRef,
    ModelIr, ModelSupportReport, ValidatedCandidateModel,
};

use report::{
    LoweringStoppedInput, SolvedReportInput, StoppedReportInput, ValidationStoppedInput,
    lowering_stopped_report, preflight_stopped_report, solved_report, validation_stopped_report,
};
pub use report::{
    SolveAssignment, SolveBackendReport, SolveEvidence, SolveEvidenceLevel, SolveLoweringReport,
    SolveReport,
};

/// Backend target and concrete backend used by a model-first solve request.
#[derive(Clone, Copy)]
pub enum SolveTarget<'request> {
    /// Lower to finite-domain CP and solve with the provided backend.
    ExactCp(&'request dyn ConstraintBackend),
    /// Lower to candidate selection and solve with the provided backend.
    CandidateSelection(&'request dyn CandidateSelectionBackend),
}

/// Public model-first solve request.
#[derive(Clone, Copy)]
pub struct SolveRequest<'request> {
    /// Normalized model to solve.
    pub model: &'request ModelIr,
    /// Backend family and concrete backend to use.
    pub target: SolveTarget<'request>,
    /// Runtime budget requested from the backend.
    pub budget: CpSolveBudget,
    /// Evidence verbosity requested for workflow-level evidence.
    pub evidence_level: SolveEvidenceLevel,
}

impl<'request> SolveRequest<'request> {
    /// Creates a model-first solve request.
    #[must_use]
    pub const fn new(model: &'request ModelIr, target: SolveTarget<'request>) -> Self {
        Self {
            model,
            target,
            budget: CpSolveBudget::Unbounded,
            evidence_level: SolveEvidenceLevel::Summary,
        }
    }

    /// Creates a finite-domain CP solve request.
    #[must_use]
    pub const fn exact_cp(
        model: &'request ModelIr,
        backend: &'request dyn ConstraintBackend,
    ) -> Self {
        Self::new(model, SolveTarget::ExactCp(backend))
    }

    /// Creates a candidate-selection solve request.
    #[must_use]
    pub const fn candidate_selection(
        model: &'request ModelIr,
        backend: &'request dyn CandidateSelectionBackend,
    ) -> Self {
        Self::new(model, SolveTarget::CandidateSelection(backend))
    }

    /// Sets the runtime solve budget.
    #[must_use]
    pub const fn with_budget(mut self, budget: CpSolveBudget) -> Self {
        self.budget = budget;
        self
    }

    /// Sets workflow-level evidence verbosity.
    #[must_use]
    pub const fn with_evidence_level(mut self, evidence_level: SolveEvidenceLevel) -> Self {
        self.evidence_level = evidence_level;
        self
    }

    /// Runs validation, lowering, capability preflight, and backend solving.
    #[must_use]
    pub fn solve(self) -> SolveReport {
        match self.target {
            SolveTarget::ExactCp(backend) => {
                solve_exact(self.model, backend, self.budget, self.evidence_level)
            }
            SolveTarget::CandidateSelection(backend) => {
                solve_candidate(self.model, backend, self.budget, self.evidence_level)
            }
        }
    }
}

fn solve_exact(
    model: &ModelIr,
    backend: &dyn ConstraintBackend,
    budget: CpSolveBudget,
    evidence_level: SolveEvidenceLevel,
) -> SolveReport {
    let validation_diagnostics = validation_diagnostics(model);
    let capabilities = backend.capabilities();
    if !validation_diagnostics.is_empty() {
        return validation_stopped_report(ValidationStoppedInput {
            model,
            backend_name: capabilities.backend.clone(),
            target: BackendTarget::FiniteDomainCp,
            lowering_target: LoweringTarget::FiniteDomainCp,
            evidence_level,
            budget,
            validation_diagnostics,
            capabilities,
        });
    }

    match model.lower_validated_to_cp_model() {
        Ok(lowering) => {
            let support_report =
                backend.support_report_with_capabilities(&lowering.model, budget, &capabilities);
            if !support_report.supported {
                return preflight_stopped_report(StoppedReportInput {
                    model,
                    target: BackendTarget::FiniteDomainCp,
                    evidence_level,
                    validation_diagnostics,
                    capabilities,
                    support_report,
                    lowering_report: SolveLoweringReport::ExactCp(lowering.report),
                });
            }
            let backend_report = backend.solve_validated(&lowering.model, budget);
            let status = backend_report.status();
            let assignment = backend_report.assignment().map(|assignment| {
                SolveAssignment::ExactCp(public_exact_assignment(model, assignment))
            });
            solved_report(SolvedReportInput {
                model,
                target: BackendTarget::FiniteDomainCp,
                evidence_level,
                validation_diagnostics,
                capabilities,
                support_report,
                lowering_report: SolveLoweringReport::ExactCp(lowering.report),
                backend_report: SolveBackendReport::ExactCp(backend_report),
                status,
                assignment,
            })
        }
        Err(error) => lowering_stopped_report(LoweringStoppedInput {
            model,
            backend_name: capabilities.backend.clone(),
            target: BackendTarget::FiniteDomainCp,
            evidence_level,
            budget,
            validation_diagnostics,
            capabilities,
            error,
        }),
    }
}

fn solve_candidate(
    model: &ModelIr,
    backend: &dyn CandidateSelectionBackend,
    budget: CpSolveBudget,
    evidence_level: SolveEvidenceLevel,
) -> SolveReport {
    let validation_diagnostics = validation_diagnostics(model);
    let capabilities = backend.capabilities();
    if !validation_diagnostics.is_empty() {
        return validation_stopped_report(ValidationStoppedInput {
            model,
            backend_name: capabilities.backend.clone(),
            target: BackendTarget::CandidateSelection,
            lowering_target: LoweringTarget::CandidateSelection,
            evidence_level,
            budget,
            validation_diagnostics,
            capabilities,
        });
    }

    match model.lower_validated_to_candidate_selection_problem() {
        Ok(lowering) => {
            let validated_model = match ValidatedCandidateModel::new(&lowering.problem) {
                Ok(validated_model) => validated_model,
                Err(error) => {
                    return candidate_request_stopped_report(
                        CandidateRequestStoppedInput::builder()
                            .model(model)
                            .evidence_level(evidence_level)
                            .validation_diagnostics(validation_diagnostics)
                            .capabilities(capabilities)
                            .budget(budget)
                            .lowering_report(lowering.report)
                            .reason(error.to_string())
                            .build(),
                    );
                }
            };
            let request = CandidateSelectionSolveRequest::builder()
                .model(validated_model)
                .budget(budget)
                .build();
            let backend_report = backend.solve_request(request).into_report();
            let status = backend_report.status();
            let support_report = candidate_terminal_support_report(
                &capabilities,
                &lowering.problem.name,
                budget,
                &status,
            );
            let assignment = backend_report.assignment().map(|assignment| {
                SolveAssignment::CandidateSelection(public_candidate_assignment(model, assignment))
            });
            solved_report(SolvedReportInput {
                model,
                target: BackendTarget::CandidateSelection,
                evidence_level,
                validation_diagnostics,
                capabilities,
                support_report,
                lowering_report: SolveLoweringReport::CandidateSelection(lowering.report),
                backend_report: SolveBackendReport::CandidateSelection(backend_report),
                status,
                assignment,
            })
        }
        Err(error) => lowering_stopped_report(LoweringStoppedInput {
            model,
            backend_name: capabilities.backend.clone(),
            target: BackendTarget::CandidateSelection,
            evidence_level,
            budget,
            validation_diagnostics,
            capabilities,
            error,
        }),
    }
}

#[derive(bon::Builder)]
struct CandidateRequestStoppedInput<'model> {
    model: &'model ModelIr,
    evidence_level: SolveEvidenceLevel,
    validation_diagnostics: Vec<ModelDiagnostic>,
    capabilities: crate::BackendCapabilities,
    budget: CpSolveBudget,
    lowering_report: crate::CandidateSelectionLoweringReport,
    reason: String,
}

fn candidate_request_stopped_report(input: CandidateRequestStoppedInput<'_>) -> SolveReport {
    let mut support_report = ModelSupportReport::new(
        &input.capabilities.backend,
        BackendTarget::CandidateSelection,
        &input.model.name,
        input.budget,
    );
    support_report.push_issue(CapabilityIssue::new(
        CapabilityIssueKind::InvalidModel,
        input.reason,
        None,
    ));
    preflight_stopped_report(StoppedReportInput {
        model: input.model,
        target: BackendTarget::CandidateSelection,
        evidence_level: input.evidence_level,
        validation_diagnostics: input.validation_diagnostics,
        support_report: support_report.with_capabilities(&input.capabilities),
        capabilities: input.capabilities,
        lowering_report: SolveLoweringReport::CandidateSelection(input.lowering_report),
    })
}

fn candidate_terminal_support_report(
    capabilities: &crate::BackendCapabilities,
    problem: &str,
    budget: CpSolveBudget,
    status: &CpSolveStatus,
) -> ModelSupportReport {
    let mut report = ModelSupportReport::new(
        &capabilities.backend,
        BackendTarget::CandidateSelection,
        problem,
        budget,
    );
    if let CpSolveStatus::Unsupported { reason } = status {
        report.push_issue(CapabilityIssue::new(
            CapabilityIssueKind::UnsupportedFeature,
            reason.clone(),
            None,
        ));
    }
    report.with_capabilities(capabilities)
}

fn validation_diagnostics(model: &ModelIr) -> Vec<ModelDiagnostic> {
    model
        .validate()
        .err()
        .map_or_default(crate::ModelValidationError::into_diagnostics)
}

fn public_exact_assignment(model: &ModelIr, assignment: &CpAssignment) -> CpAssignment {
    let mut public_assignment = CpAssignment::default();
    for entry in &model.output_map.entries {
        if let ModelEntityRef::Entity(normalized_id) = &entry.normalized_id
            && let Some(value) = assignment.get(normalized_id)
        {
            public_assignment.insert(entry.public_id.clone(), value);
        }
    }
    public_assignment
}

fn public_candidate_assignment(
    model: &ModelIr,
    assignment: &CandidateSelectionAssignment,
) -> CandidateSelectionAssignment {
    let mut public_assignment = CandidateSelectionAssignment::default();
    for entry in &model.output_map.entries {
        match &entry.normalized_id {
            ModelEntityRef::Entity(item) => {
                if let Some(candidate) = assignment.get(item) {
                    public_assignment.insert(entry.public_id.clone(), candidate.clone());
                }
            }
            ModelEntityRef::ChoiceCandidate(candidate) => {
                if assignment.selects(candidate) {
                    public_assignment.insert(entry.public_id.clone(), candidate.candidate.clone());
                }
            }
        }
    }
    public_assignment
}
