// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Solve observability projections.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    BackendEvidence, BackendTarget, CapabilityIssue, CpSolveStatus, SolveBackendReport, SolveReport,
};

use super::{
    CheckerStatus, ObservabilityEventName, ObservabilityMissingReason, ObservabilityPhase,
    ObservabilitySpan, ObservedValue, ProfileArtifactMetadata, ProofStatus, RunMetadata,
    RuntimeMetrics, ScoreObservation, backend_presentation,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
enum SolveSummarySchema {
    #[serde(rename = "solve-observability-v1")]
    V1,
}

/// Versioned JSONL-friendly summary row for one model-first solve.
#[expect(
    clippy::partial_pub_fields,
    reason = "the solve discriminator is private while its typed summary remains readable"
)]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SolveSummaryRecord {
    schema: SolveSummarySchema,
    /// Stable event name.
    pub event_name: ObservabilityEventName,
    /// Stable span fields for trace/log projections.
    pub span: ObservabilitySpan,
    /// Run identity and benchmark metadata.
    pub run: RunMetadata,
    /// Source model name from the solve report.
    pub source_model: String,
    /// Backend target family.
    pub target: BackendTarget,
    /// Backend that produced the runtime report or support decision.
    pub backend: String,
    /// Runtime status.
    pub status: CpSolveStatus,
    /// Proof category derived from the runtime status.
    pub proof_status: ProofStatus,
    /// Checker status supplied by the caller after independent validation.
    pub checker_status: CheckerStatus,
    /// Objective value reported by the backend.
    pub objective: ObservedValue<ScoreObservation>,
    /// Best bound when the backend can report one.
    pub best_bound: ObservedValue<ScoreObservation>,
    /// Optimality gap when the backend can report one.
    pub gap: ObservedValue<ScoreObservation>,
    /// Typed backend/capability evidence.
    pub capability_evidence: Vec<BackendEvidence>,
    /// Preflight capability diagnostics.
    pub support_diagnostics: Vec<CapabilityIssue>,
    /// Complete assignments visited when the backend can report it.
    pub assignments_visited: ObservedValue<u64>,
    /// Runtime counters and feasible-solution timing.
    pub runtime: RuntimeMetrics,
    /// CPU and memory profiling artifacts linked to this run.
    pub profiles: Vec<ProfileArtifactMetadata>,
}

impl SolveSummaryRecord {
    /// Builds a solve observability row from a model-first solve report.
    #[must_use]
    pub fn from_report(
        report: &SolveReport,
        run: RunMetadata,
        checker_status: CheckerStatus,
        runtime: RuntimeMetrics,
        profiles: Vec<ProfileArtifactMetadata>,
    ) -> Self {
        let backend = backend_name(report);
        Self {
            schema: SolveSummarySchema::V1,
            event_name: ObservabilityEventName::SolveSummary,
            span: ObservabilitySpan::new(ObservabilityPhase::Solve, &run)
                .with_backend(backend.clone()),
            run,
            source_model: report.model.clone(),
            target: report.target,
            backend,
            status: report.status.clone(),
            proof_status: proof_status(&report.status),
            checker_status,
            objective: backend_score(report),
            best_bound: ObservedValue::unavailable(ObservabilityMissingReason::BackendDidNotReport),
            gap: ObservedValue::unavailable(ObservabilityMissingReason::BackendDidNotReport),
            capability_evidence: sorted_evidence(report),
            support_diagnostics: report.support_report.diagnostics.clone(),
            assignments_visited: assignments_visited(report),
            runtime,
            profiles,
        }
    }
}

fn backend_name(report: &SolveReport) -> String {
    match &report.backend_report {
        Some(SolveBackendReport::ExactCp(backend_report)) => {
            backend_presentation(backend_report.backend())
        }
        Some(SolveBackendReport::CandidateSelection(backend_report)) => {
            backend_presentation(backend_report.backend())
        }
        None => report.support_report.backend.clone(),
    }
}

fn backend_score(report: &SolveReport) -> ObservedValue<ScoreObservation> {
    match &report.backend_report {
        Some(SolveBackendReport::ExactCp(backend_report)) => backend_report
            .score()
            .map(ScoreObservation::from)
            .map_or_else(score_unavailable, ObservedValue::reported),
        Some(SolveBackendReport::CandidateSelection(backend_report)) => backend_report
            .score()
            .map(ScoreObservation::from_unevaluated)
            .map_or_else(score_unavailable, ObservedValue::reported),
        None => score_unavailable(),
    }
}

const fn score_unavailable() -> ObservedValue<ScoreObservation> {
    ObservedValue::unavailable(ObservabilityMissingReason::BackendDidNotReport)
}

fn assignments_visited(report: &SolveReport) -> ObservedValue<u64> {
    let count = match &report.backend_report {
        Some(SolveBackendReport::ExactCp(backend_report)) => backend_report.assignments_visited(),
        Some(SolveBackendReport::CandidateSelection(backend_report)) => {
            backend_report.assignments_visited()
        }
        None => None,
    };
    count.map_or_else(
        || ObservedValue::unavailable(ObservabilityMissingReason::BackendDidNotReport),
        ObservedValue::reported,
    )
}

const fn proof_status(status: &CpSolveStatus) -> ProofStatus {
    match status {
        CpSolveStatus::Optimal => ProofStatus::ProvenOptimal,
        CpSolveStatus::Feasible => ProofStatus::Feasible,
        CpSolveStatus::Infeasible => ProofStatus::ProvenInfeasible,
        CpSolveStatus::Unknown => ProofStatus::Unknown,
        CpSolveStatus::Unsupported { .. } => ProofStatus::Unsupported,
    }
}

fn sorted_evidence(report: &SolveReport) -> Vec<BackendEvidence> {
    let mut evidence_by_label = BTreeMap::new();
    insert_evidence(&mut evidence_by_label, report.capabilities.evidence.clone());
    insert_evidence(
        &mut evidence_by_label,
        report.support_report.evidence.iter().cloned(),
    );
    match &report.backend_report {
        Some(SolveBackendReport::ExactCp(backend_report)) => {
            insert_evidence(
                &mut evidence_by_label,
                backend_report.evidence().iter().cloned(),
            );
        }
        Some(SolveBackendReport::CandidateSelection(backend_report)) => {
            insert_evidence(
                &mut evidence_by_label,
                backend_report.evidence().iter().cloned(),
            );
        }
        None => {}
    }
    evidence_by_label.into_values().collect()
}

fn insert_evidence(
    evidence_by_label: &mut BTreeMap<String, BackendEvidence>,
    evidence: impl IntoIterator<Item = BackendEvidence>,
) {
    for entry in evidence {
        evidence_by_label.entry(entry.label()).or_insert(entry);
    }
}
