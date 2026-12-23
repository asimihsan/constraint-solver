// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Model-first solve reports and report assembly helpers.

#![allow(
    clippy::field_scoped_visibility_modifiers,
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "rustfmt rewrites pub(in super) to pub(super), while plain pub would leak private-module helpers"
)]

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

use crate::{
    AdapterLimitation, BackendCapabilities, BackendEvidence, BackendTarget,
    CandidateSelectionAssignment, CandidateSelectionLoweringReport, CandidateSelectionReport,
    CapabilityIssue, CapabilityIssueKind, CpAssignment, CpLoweringReport, CpSolveBudget,
    CpSolveReport, CpSolveStatus, LoweringDiagnostic, LoweringDiagnosticKind, LoweringEvidence,
    LoweringTarget, ModelDiagnostic, ModelIr, ModelSupportReport, UnsupportedLowering,
};

/// Requested workflow evidence verbosity.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum SolveEvidenceLevel {
    /// Include workflow-level evidence only.
    #[default]
    Summary,
    /// Include nested lowering, support, and backend evidence labels too.
    Full,
}

/// Model-first solve report.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SolveReport {
    /// Source model name.
    pub model: String,
    /// Backend target family used for lowering and solving.
    pub target: BackendTarget,
    /// Requested workflow evidence verbosity.
    pub evidence_level: SolveEvidenceLevel,
    /// Structured model validation diagnostics collected before lowering.
    pub validation_diagnostics: Vec<ModelDiagnostic>,
    /// Static backend capability snapshot.
    pub capabilities: BackendCapabilities,
    /// Per-model/backend preflight support report.
    pub support_report: ModelSupportReport,
    /// Lowering report or lowering-failure diagnostics.
    pub lowering_report: SolveLoweringReport,
    /// Runtime backend report when preflight succeeds.
    pub backend_report: Option<SolveBackendReport>,
    /// Runtime status, or unsupported when validation/lowering/preflight stops.
    pub status: CpSolveStatus,
    /// Public assignment map returned by the backend, if any.
    pub assignment: Option<SolveAssignment>,
    /// Workflow-level typed evidence.
    pub evidence: Vec<SolveEvidence>,
}

/// Typed evidence emitted by the model-first solve workflow.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum SolveEvidence {
    /// A solve workflow was run for a source model.
    Workflow {
        /// Source model name.
        model: String,
    },
    /// Backend target selected for solving.
    Target {
        /// Backend target family.
        target: BackendTarget,
    },
    /// Nested lowering evidence included by full reports.
    Lowering {
        /// Lowering evidence.
        evidence: LoweringEvidence,
    },
    /// Nested preflight support evidence included by full reports.
    Support {
        /// Backend support evidence.
        evidence: BackendEvidence,
    },
    /// Nested backend runtime evidence included by full reports.
    Backend {
        /// Backend runtime evidence.
        evidence: BackendEvidence,
    },
}

impl SolveEvidence {
    /// Stable text label for human-readable reports and set membership checks.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Workflow { model } => format!("solve-workflow:{model}"),
            Self::Target { target } => format!("solve-target:{}", target.label()),
            Self::Lowering { evidence } => evidence.label(),
            Self::Support { evidence } | Self::Backend { evidence } => evidence.label(),
        }
    }
}

/// Lowering evidence recorded by a model-first solve.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum SolveLoweringReport {
    /// Successful finite-domain CP lowering.
    ExactCp(CpLoweringReport),
    /// Successful candidate-selection lowering.
    CandidateSelection(CandidateSelectionLoweringReport),
    /// Lowering failed before backend preflight could run on a lowered model.
    Unsupported {
        /// Requested lowering target.
        target: LoweringTarget,
        /// Deterministic lowering diagnostics.
        diagnostics: Vec<LoweringDiagnostic>,
    },
}

/// Runtime backend report recorded by a model-first solve.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum SolveBackendReport {
    /// Finite-domain CP backend report.
    ExactCp(CpSolveReport),
    /// Candidate-selection backend report.
    CandidateSelection(CandidateSelectionReport),
}

/// Public assignment map returned by a model-first solve.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum SolveAssignment {
    /// Finite-domain integer assignment.
    ExactCp(CpAssignment),
    /// Candidate-selection assignment keyed by public output IDs.
    ///
    /// Output entries targeting a choice item map the public ID to the selected
    /// candidate. Output entries targeting a specific choice candidate are
    /// present only when that candidate is selected.
    CandidateSelection(CandidateSelectionAssignment),
}

pub(super) struct StoppedReportInput<'report> {
    pub(super) model: &'report ModelIr,
    pub(super) target: BackendTarget,
    pub(super) evidence_level: SolveEvidenceLevel,
    pub(super) validation_diagnostics: Vec<ModelDiagnostic>,
    pub(super) capabilities: BackendCapabilities,
    pub(super) support_report: ModelSupportReport,
    pub(super) lowering_report: SolveLoweringReport,
}

pub(super) fn preflight_stopped_report(input: StoppedReportInput<'_>) -> SolveReport {
    let evidence = report_evidence(
        input.model,
        input.target,
        input.evidence_level,
        Some(&input.lowering_report),
        Some(&input.support_report),
        None,
    );
    SolveReport {
        model: input.model.name.clone(),
        target: input.target,
        evidence_level: input.evidence_level,
        validation_diagnostics: input.validation_diagnostics,
        capabilities: input.capabilities,
        support_report: input.support_report,
        lowering_report: input.lowering_report,
        backend_report: None,
        status: CpSolveStatus::Unsupported {
            reason: "backend support preflight failed".to_owned(),
        },
        assignment: None,
        evidence,
    }
}

pub(super) struct ValidationStoppedInput<'report> {
    pub(super) model: &'report ModelIr,
    pub(super) backend_name: String,
    pub(super) target: BackendTarget,
    pub(super) lowering_target: LoweringTarget,
    pub(super) evidence_level: SolveEvidenceLevel,
    pub(super) budget: CpSolveBudget,
    pub(super) validation_diagnostics: Vec<ModelDiagnostic>,
    pub(super) capabilities: BackendCapabilities,
}

pub(super) fn validation_stopped_report(input: ValidationStoppedInput<'_>) -> SolveReport {
    let lowering_report =
        invalid_lowering_report(input.lowering_target, &input.validation_diagnostics);
    let support_report = validation_failure_support_report(
        &input.backend_name,
        input.target,
        input.model,
        input.budget,
        &input.capabilities,
        &input.validation_diagnostics,
    );
    let evidence = report_evidence(
        input.model,
        input.target,
        input.evidence_level,
        Some(&lowering_report),
        Some(&support_report),
        None,
    );
    SolveReport {
        model: input.model.name.clone(),
        target: input.target,
        evidence_level: input.evidence_level,
        validation_diagnostics: input.validation_diagnostics,
        capabilities: input.capabilities,
        support_report,
        lowering_report,
        backend_report: None,
        status: CpSolveStatus::Unsupported {
            reason: "model validation failed".to_owned(),
        },
        assignment: None,
        evidence,
    }
}

pub(super) struct LoweringStoppedInput<'report> {
    pub(super) model: &'report ModelIr,
    pub(super) backend_name: String,
    pub(super) target: BackendTarget,
    pub(super) evidence_level: SolveEvidenceLevel,
    pub(super) budget: CpSolveBudget,
    pub(super) validation_diagnostics: Vec<ModelDiagnostic>,
    pub(super) capabilities: BackendCapabilities,
    pub(super) error: UnsupportedLowering,
}

pub(super) fn lowering_stopped_report(input: LoweringStoppedInput<'_>) -> SolveReport {
    let lowering_report = SolveLoweringReport::Unsupported {
        target: input.error.target.clone(),
        diagnostics: input.error.diagnostics.clone(),
    };
    let support_report = lowering_failure_support_report(
        &input.backend_name,
        input.target,
        input.model,
        input.budget,
        &input.capabilities,
        input.error,
    );
    let evidence = report_evidence(
        input.model,
        input.target,
        input.evidence_level,
        Some(&lowering_report),
        Some(&support_report),
        None,
    );
    SolveReport {
        model: input.model.name.clone(),
        target: input.target,
        evidence_level: input.evidence_level,
        validation_diagnostics: input.validation_diagnostics,
        capabilities: input.capabilities,
        support_report,
        lowering_report,
        backend_report: None,
        status: CpSolveStatus::Unsupported {
            reason: "model lowering failed".to_owned(),
        },
        assignment: None,
        evidence,
    }
}

fn invalid_lowering_report(
    target: LoweringTarget,
    diagnostics: &[ModelDiagnostic],
) -> SolveLoweringReport {
    SolveLoweringReport::Unsupported {
        target,
        diagnostics: diagnostics
            .iter()
            .map(|diagnostic| LoweringDiagnostic {
                kind: LoweringDiagnosticKind::InvalidModel,
                message: diagnostic.message.clone(),
                source_ids: diagnostic.source_ids.clone(),
                entity_ids: diagnostic.entity_ids.clone(),
            })
            .collect(),
    }
}

fn validation_failure_support_report(
    backend_name: &str,
    target: BackendTarget,
    model: &ModelIr,
    budget: CpSolveBudget,
    capabilities: &BackendCapabilities,
    diagnostics: &[ModelDiagnostic],
) -> ModelSupportReport {
    let mut report = ModelSupportReport::new(backend_name, target, &model.name, budget);
    for diagnostic in diagnostics {
        report.push_issue(CapabilityIssue::new(
            CapabilityIssueKind::InvalidModel,
            diagnostic.message.clone(),
            None,
        ));
    }
    report.with_capabilities(capabilities)
}

fn lowering_failure_support_report(
    backend_name: &str,
    target: BackendTarget,
    model: &ModelIr,
    budget: CpSolveBudget,
    capabilities: &BackendCapabilities,
    error: UnsupportedLowering,
) -> ModelSupportReport {
    let mut report = ModelSupportReport::new(backend_name, target, &model.name, budget);
    for diagnostic in error.diagnostics {
        let issue = match diagnostic.kind {
            LoweringDiagnosticKind::UnsafeDomainMaterialization => {
                CapabilityIssue::adapter_limitation(
                    diagnostic.message,
                    None,
                    AdapterLimitation::UnsafeDomainMaterialization,
                )
            }
            LoweringDiagnosticKind::InvalidModel
            | LoweringDiagnosticKind::UnsupportedFeature
            | LoweringDiagnosticKind::UnsupportedMixedModel
            | LoweringDiagnosticKind::LossyConversion => CapabilityIssue::new(
                lowering_issue_kind(diagnostic.kind),
                diagnostic.message,
                None,
            ),
        };
        report.push_issue(issue);
    }
    report.with_capabilities(capabilities)
}

const fn lowering_issue_kind(kind: LoweringDiagnosticKind) -> CapabilityIssueKind {
    match kind {
        LoweringDiagnosticKind::InvalidModel => CapabilityIssueKind::InvalidModel,
        LoweringDiagnosticKind::UnsupportedFeature
        | LoweringDiagnosticKind::UnsupportedMixedModel => CapabilityIssueKind::UnsupportedFeature,
        LoweringDiagnosticKind::LossyConversion
        | LoweringDiagnosticKind::UnsafeDomainMaterialization => CapabilityIssueKind::LossyLowering,
    }
}

pub(super) struct SolvedReportInput<'report> {
    pub(super) model: &'report ModelIr,
    pub(super) target: BackendTarget,
    pub(super) evidence_level: SolveEvidenceLevel,
    pub(super) validation_diagnostics: Vec<ModelDiagnostic>,
    pub(super) capabilities: BackendCapabilities,
    pub(super) support_report: ModelSupportReport,
    pub(super) lowering_report: SolveLoweringReport,
    pub(super) backend_report: SolveBackendReport,
    pub(super) status: CpSolveStatus,
    pub(super) assignment: Option<SolveAssignment>,
}

pub(super) fn solved_report(input: SolvedReportInput<'_>) -> SolveReport {
    let evidence = report_evidence(
        input.model,
        input.target,
        input.evidence_level,
        Some(&input.lowering_report),
        Some(&input.support_report),
        Some(&input.backend_report),
    );
    SolveReport {
        model: input.model.name.clone(),
        target: input.target,
        evidence_level: input.evidence_level,
        validation_diagnostics: input.validation_diagnostics,
        capabilities: input.capabilities,
        support_report: input.support_report,
        lowering_report: input.lowering_report,
        backend_report: Some(input.backend_report),
        status: input.status,
        assignment: input.assignment,
        evidence,
    }
}

fn report_evidence(
    model: &ModelIr,
    target: BackendTarget,
    evidence_level: SolveEvidenceLevel,
    lowering_report: Option<&SolveLoweringReport>,
    maybe_support_report: Option<&ModelSupportReport>,
    backend_report: Option<&SolveBackendReport>,
) -> Vec<SolveEvidence> {
    let mut evidence = vec![
        SolveEvidence::Workflow {
            model: model.name.clone(),
        },
        SolveEvidence::Target { target },
    ];
    if evidence_level == SolveEvidenceLevel::Full {
        extend_lowering_evidence(&mut evidence, lowering_report);
        if let Some(support) = maybe_support_report {
            evidence.extend(
                support
                    .evidence
                    .iter()
                    .cloned()
                    .map(|item| SolveEvidence::Support { evidence: item }),
            );
        }
        extend_backend_evidence(&mut evidence, backend_report);
    }
    dedup_evidence(evidence)
}

fn extend_lowering_evidence(
    evidence: &mut Vec<SolveEvidence>,
    maybe_report: Option<&SolveLoweringReport>,
) {
    match maybe_report {
        Some(SolveLoweringReport::ExactCp(report)) => {
            evidence.extend(
                report
                    .evidence
                    .iter()
                    .cloned()
                    .map(|item| SolveEvidence::Lowering { evidence: item }),
            );
        }
        Some(SolveLoweringReport::CandidateSelection(report)) => {
            evidence.extend(
                report
                    .evidence
                    .iter()
                    .cloned()
                    .map(|item| SolveEvidence::Lowering { evidence: item }),
            );
        }
        Some(SolveLoweringReport::Unsupported { .. }) | None => {}
    }
}

fn extend_backend_evidence(
    evidence: &mut Vec<SolveEvidence>,
    maybe_report: Option<&SolveBackendReport>,
) {
    match maybe_report {
        Some(SolveBackendReport::ExactCp(report)) => {
            evidence.extend(
                report
                    .evidence()
                    .iter()
                    .cloned()
                    .map(|item| SolveEvidence::Backend { evidence: item }),
            );
        }
        Some(SolveBackendReport::CandidateSelection(report)) => {
            evidence.extend(
                report
                    .evidence()
                    .iter()
                    .cloned()
                    .map(|item| SolveEvidence::Backend { evidence: item }),
            );
        }
        None => {}
    }
}

fn dedup_evidence(evidence: Vec<SolveEvidence>) -> Vec<SolveEvidence> {
    let mut seen = BTreeSet::new();
    let mut deduped = Vec::new();
    for item in evidence {
        if seen.insert(item.label()) {
            deduped.push(item);
        }
    }
    deduped
}
