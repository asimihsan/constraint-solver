// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Candidate-level LNS observability rows.

use serde::{Deserialize, Serialize};

use crate::{
    EvaluatedScore, LnsIterationReport, LnsReport, RepairAssignmentFingerprint,
    RepairCandidateEvaluation, RepairCandidateEvaluationOutcome, RepairCandidateId,
    RepairFingerprintStatus, SourceLabel,
};

use super::{CandidateRejectionReason, LnsObservabilityOptions, MemoryDecision};
use crate::observability::ScoreObservation;
use crate::{
    CheckerStatus, ObservabilityEventName, ObservabilityPhase, ObservabilitySpan, ObservedValue,
    RunMetadata,
};

/// JSONL-friendly row for one evaluated repair candidate.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsCandidateObservabilityRecord {
    /// Stable event name.
    pub event_name: ObservabilityEventName,
    /// Stable span fields for trace/log projections.
    pub span: ObservabilitySpan,
    /// Run identity and benchmark metadata.
    pub run: RunMetadata,
    /// Fixture or scenario name.
    pub fixture: String,
    /// Iteration number.
    pub iteration: u64,
    /// Neighborhood name.
    pub neighborhood: String,
    /// Candidate ID.
    pub candidate_id: RepairCandidateId,
    /// Stable fingerprint of the scoped assignment evaluated for this candidate.
    pub assignment_fingerprint: RepairAssignmentFingerprint,
    /// Zero-based rank within the repair pool returned by the backend.
    pub repair_pool_rank: u64,
    /// Candidate source label.
    pub source_label: SourceLabel,
    /// Candidate source fingerprint status.
    pub fingerprint_status: RepairFingerprintStatus,
    /// Backend score estimate.
    pub backend_estimate: Option<ScoreObservation>,
    /// Scoped assignment size when retained in the source report.
    pub scoped_assignment_size: ObservedValue<usize>,
    /// Assignments removed before domain application.
    pub ignored_assignment_count: usize,
    /// Checker status supplied by the caller after validation.
    pub checker_status: CheckerStatus,
    /// Closed trial measurement, including the complete cause of a refused trial.
    pub evaluation: crate::TrialMeasurement<crate::MeasuredRepairCandidateEvidence>,
}

impl LnsCandidateObservabilityRecord {
    pub(in crate::observability::lns) fn from_candidate(
        report: &LnsReport,
        iteration: &LnsIterationReport,
        candidate: &RepairCandidateEvaluation,
        options: &LnsObservabilityOptions,
    ) -> Self {
        Self {
            event_name: ObservabilityEventName::LnsCandidate,
            span: ObservabilitySpan::new(ObservabilityPhase::CandidateEvaluation, &options.run)
                .with_backend(iteration.backend.clone())
                .with_iteration(iteration.iteration)
                .with_candidate_id(candidate.candidate_id.clone()),
            run: options.run.clone(),
            fixture: report.fixture.clone(),
            iteration: iteration.iteration,
            neighborhood: iteration.neighborhood.name.clone(),
            candidate_id: candidate.candidate_id.clone(),
            assignment_fingerprint: candidate.assignment_fingerprint.clone(),
            repair_pool_rank: candidate.repair_pool_rank,
            source_label: candidate.source.label.clone(),
            fingerprint_status: candidate.fingerprint_status.clone(),
            backend_estimate: candidate
                .repair_score_estimate
                .as_ref()
                .map(ScoreObservation::from_unevaluated),
            scoped_assignment_size: ObservedValue::reported(candidate.scoped_assignment_size),
            ignored_assignment_count: candidate.ignored_assignment_count,
            checker_status: options
                .checker_status_for_candidate(iteration.iteration, &candidate.candidate_id),
            evaluation: candidate.evaluation.to_evidence(),
        }
    }

    /// Authoritative score only when this candidate was measured.
    #[must_use]
    pub fn post_apply_score(&self) -> Option<&EvaluatedScore> {
        self.evaluation
            .measured()
            .map(|measured| &measured.post_apply_score)
    }

    /// Exact score movement only when this candidate was measured.
    #[must_use]
    pub fn score_delta(&self) -> Option<&crate::ScoreDelta> {
        self.evaluation.measured()?.score_delta.as_ref()
    }

    /// Selection exists only inside a successful measurement.
    #[must_use]
    pub fn selected(&self) -> bool {
        self.evaluation
            .measured()
            .is_some_and(|measured| measured.selected)
    }

    /// Derives the public outcome from the sole measurement authority.
    #[must_use]
    pub fn outcome(&self) -> RepairCandidateEvaluationOutcome {
        self.evaluation.outcome()
    }

    /// Search-memory decision, absent before measurement.
    #[must_use]
    pub fn memory_decision(&self) -> MemoryDecision {
        memory_decision(
            self.outcome(),
            self.evaluation
                .measured()
                .and_then(|measured| measured.memory.as_ref()),
        )
    }

    /// Reason the candidate was not selected, derived without a score substitute.
    #[must_use]
    pub fn rejection_reason(&self) -> Option<CandidateRejectionReason> {
        if self.selected() {
            return None;
        }
        Some(match self.outcome() {
            RepairCandidateEvaluationOutcome::Viable => CandidateRejectionReason::NotSelected,
            RepairCandidateEvaluationOutcome::RejectedByStaleFingerprint => {
                CandidateRejectionReason::StaleFingerprint
            }
            RepairCandidateEvaluationOutcome::Refused => {
                CandidateRejectionReason::EvaluationRefused
            }
            RepairCandidateEvaluationOutcome::RejectedByMemory => CandidateRejectionReason::Memory,
            RepairCandidateEvaluationOutcome::RejectedByAcceptance => {
                CandidateRejectionReason::Acceptance
            }
        })
    }
}

pub(in crate::observability::lns) fn candidate_memory_decision(
    candidate: &RepairCandidateEvaluation,
) -> MemoryDecision {
    memory_decision(candidate.outcome(), candidate.memory())
}

fn memory_decision(
    outcome: RepairCandidateEvaluationOutcome,
    memory: Option<&crate::LnsMemoryReport>,
) -> MemoryDecision {
    if outcome == RepairCandidateEvaluationOutcome::RejectedByMemory {
        MemoryDecision::Rejected
    } else if memory.is_some_and(|report| !report.is_empty()) {
        MemoryDecision::Passed
    } else {
        MemoryDecision::NotChecked
    }
}
