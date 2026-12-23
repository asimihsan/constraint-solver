// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS evidence and report types.

#[path = "report/decode.rs"]
pub(in crate::lns) mod decode;
#[path = "report/options.rs"]
mod options;
#[path = "report/returned_origin.rs"]
pub(in crate::lns) mod returned_origin;

pub use constraint_solver_model::{
    SCORE_DELTA_SCHEMA_VERSION, ScoreDelta, ScoreDeltaValidationError,
};
pub use decode::{LnsEnvelopeDecodeError, LnsSchemaVersionError};
pub use options::{LnsEvidenceKind, LnsOptions};
pub use returned_origin::{LnsProposalOccurrenceIdentity, LnsReturnedStateOrigin};

use serde::{Deserialize, Serialize};

use crate::{
    EvaluatedScore, MultiLevelAcceptanceReport, MultiLevelScore, RepairCandidateId, RepairEvidence,
    ScoreArithmeticError, SearchOutcome, StopReason, ViolationKey, problem::ViolationSummary,
    repair::RepairCapabilities,
};

use super::{
    FailureExplanation, ForcedUnfreezeHint, LnsArchiveEvent, LnsArchiveFeedback, LnsArchiveReport,
    LnsDecisionStream, LnsExplorationPhaseReport, LnsFinalStateReport, Neighborhood,
    NeighborhoodDifficultyDecision, build_failure::LnsRepairBuildFailureEvidence,
    candidate::RepairCandidateEvaluation, memory::LnsMemoryReport,
};

/// Serialization version for multi-level LNS iteration reports.
pub const LNS_ITERATION_REPORT_SCHEMA_VERSION: u32 = 9;
/// Serialization version for multi-level LNS run reports.
pub const LNS_REPORT_SCHEMA_VERSION: u32 = 19;
/// Feedback outcome derived from one selected neighborhood attempt.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum NeighborhoodOutcomeKind {
    /// The selected neighborhood produced a new best domain-owned score.
    NewBest,
    /// The selected neighborhood produced an accepted improving candidate.
    AcceptedImprovement,
    /// The selected neighborhood produced an accepted non-improving candidate.
    AcceptedNonImprovement,
    /// The selected neighborhood produced a repaired candidate that was rejected.
    Rejected,
    /// The selected neighborhood produced a candidate rejected by LNS memory.
    RejectedByMemory,
    /// The selected repair subproblem was infeasible.
    Infeasible,
    /// The selected repair subproblem was unsupported by the backend.
    Unsupported,
    /// The domain could not build a valid repair subproblem.
    BuildFailed,
    /// The selected repair attempt timed out or stopped without a candidate.
    Timeout,
}

impl NeighborhoodOutcomeKind {
    /// Returns true when this attempt produced a repaired candidate that the
    /// domain could evaluate or reject.
    #[must_use]
    pub const fn produced_repair_candidate(&self) -> bool {
        match self {
            Self::NewBest
            | Self::AcceptedImprovement
            | Self::AcceptedNonImprovement
            | Self::Rejected
            | Self::RejectedByMemory => true,
            Self::Infeasible | Self::Unsupported | Self::BuildFailed | Self::Timeout => false,
        }
    }

    /// Returns true when the attempt timed out or stopped before producing a
    /// usable candidate for domain scoring.
    #[must_use]
    pub const fn timeout_or_no_candidate(&self) -> bool {
        match self {
            Self::Timeout | Self::Unsupported | Self::BuildFailed => true,
            Self::NewBest
            | Self::AcceptedImprovement
            | Self::AcceptedNonImprovement
            | Self::Rejected
            | Self::RejectedByMemory
            | Self::Infeasible => false,
        }
    }

    /// Returns true when the outcome improved the current state.
    #[must_use]
    pub const fn improves_current_score(&self) -> bool {
        match self {
            Self::NewBest | Self::AcceptedImprovement => true,
            Self::AcceptedNonImprovement
            | Self::Rejected
            | Self::RejectedByMemory
            | Self::Infeasible
            | Self::Unsupported
            | Self::BuildFailed
            | Self::Timeout => false,
        }
    }
}

/// Feedback delivered to neighborhood selectors after each repair attempt.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NeighborhoodFeedback {
    /// Iteration number that produced this feedback.
    pub iteration: u64,
    /// Total iteration budget supplied to the LNS run.
    pub budget_iterations: u64,
    /// Remaining iteration budget after this attempt.
    pub remaining_iterations: u64,
    /// Selected neighborhood.
    pub neighborhood: Neighborhood,
    /// Feedback outcome category.
    pub outcome: NeighborhoodOutcomeKind,
    /// Backend repair status.
    pub repair_status: LnsRepairStatus,
    /// Score before repair.
    pub pre_repair_score: EvaluatedScore,
    /// Domain-owned score after applying a repair assignment, when available.
    pub post_apply_score: Option<EvaluatedScore>,
    /// Difference from pre-repair score to post-apply score, when available.
    pub score_delta: Option<ScoreDelta>,
    /// Checked arithmetic failure while deriving the score delta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score_delta_error: Option<ScoreArithmeticError>,
    /// Best domain-owned score after this iteration.
    pub best_score: EvaluatedScore,
    /// Number of candidate attempts, including stale and explicitly refused trials.
    #[serde(default)]
    pub candidate_count: usize,
    /// Selected candidate ID, when a candidate was accepted.
    #[serde(default)]
    pub selected_candidate_id: Option<RepairCandidateId>,
    /// Representative repaired candidate used for iteration evidence and
    /// downstream joins. For accepted repairs this is the selected candidate;
    /// for rejected repair pools this is the rejected candidate whose trial
    /// supplied the iteration report.
    #[serde(default)]
    pub representative_candidate_id: Option<RepairCandidateId>,
    /// Selector-facing complete-state archive feedback.
    #[serde(default)]
    pub archive: LnsArchiveFeedback,
    /// Backend-neutral failure explanation, when repair failed.
    #[serde(default)]
    pub failure_explanation: Option<FailureExplanation>,
}

impl NeighborhoodFeedback {
    /// Builds selector feedback from an iteration report and outcome kind.
    #[must_use]
    pub fn from_iteration(
        report: &LnsIterationReport,
        outcome: NeighborhoodOutcomeKind,
        budget_iterations: u64,
    ) -> Self {
        let consumed_iterations = report.iteration.saturating_add(1);
        let remaining_iterations = budget_iterations.saturating_sub(consumed_iterations);
        Self {
            iteration: report.iteration,
            budget_iterations,
            remaining_iterations,
            neighborhood: report.neighborhood.clone(),
            outcome,
            repair_status: report.repair_status.clone(),
            pre_repair_score: report.pre_repair_score.clone(),
            post_apply_score: report.post_apply_score.clone(),
            score_delta: report.score_delta.clone(),
            score_delta_error: report.score_delta_error.clone(),
            best_score: report.best_score.clone(),
            candidate_count: report.candidate_evaluations.len(),
            selected_candidate_id: report.selected_candidate_id.clone(),
            representative_candidate_id: report.representative_candidate_id.clone(),
            archive: LnsArchiveFeedback::from_events(&report.archive_events),
            failure_explanation: report.failure_explanation.clone(),
        }
    }

    /// Returns the target size/severity decision used by the selector, when
    /// the selected neighborhood carried one.
    #[must_use]
    pub const fn difficulty_decision(&self) -> Option<&NeighborhoodDifficultyDecision> {
        self.neighborhood.difficulty_decision.as_ref()
    }

    /// Returns whether a failed repair attempt carried typed or coarse
    /// explanation evidence that can justify expanding the neighborhood.
    #[must_use]
    pub fn infeasible_core_is_explained(&self) -> bool {
        self.failure_explanation
            .as_ref()
            .is_some_and(FailureExplanation::has_selector_signal)
            || matches!(
                &self.repair_status,
                LnsRepairStatus::Built {
                    outcome: LnsBuiltRepairStatus::Infeasible { core },
                    ..
                } if !core.is_empty()
            )
    }

    /// Returns forced-unfreeze hints carried by the failure explanation.
    #[must_use]
    pub fn forced_unfreeze_hints(&self) -> &[ForcedUnfreezeHint] {
        self.failure_explanation
            .as_ref()
            .map_or(&[], FailureExplanation::forced_unfreeze_hints)
    }

    /// Returns whether this iteration restored a complete archived state.
    #[must_use]
    pub const fn archive_restored_state(&self) -> bool {
        self.archive.restored_state()
    }
}

/// Repair status recorded by one LNS iteration.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum LnsRepairStatus {
    /// A validated subproblem was constructed; `outcome` records the
    /// post-construction backend-facing phase for that exact realized scope.
    /// The phase may terminate in local pre-backend validation, so this arm is
    /// not a claim that the backend was invoked.
    Built {
        /// Exact validated scope constructed for the backend-facing attempt.
        scope: crate::RepairScopeReport,
        /// Post-construction backend-facing outcome, including local
        /// pre-backend validation failures.
        outcome: LnsBuiltRepairStatus,
    },
    /// The domain could not build the selected repair subproblem.
    BuildFailed {
        /// Typed build failure.
        failure: LnsRepairBuildFailureEvidence,
    },
}

/// Backend-facing outcome after a repair subproblem was successfully built.
///
/// The backend-facing phase can reject work locally before invoking a backend
/// (for example, when selector authority rejects a requested pool), or it can
/// record the backend's returned outcome. The variants preserve that machine
/// provenance in their typed payloads; `Built` therefore records construction,
/// not successful backend invocation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum LnsBuiltRepairStatus {
    /// The backend returned a repair assignment.
    Repaired,
    /// The backend reported infeasibility.
    Infeasible {
        /// Optional core keys returned by the backend.
        core: Vec<ViolationKey>,
    },
    /// The backend does not support the selected subproblem.
    Unsupported {
        /// Diagnostic reason.
        reason: String,
    },
    /// The backend-facing phase rejected a structurally invalid repair batch.
    ///
    /// This includes local pre-backend authority checks and validation of a
    /// backend-returned batch; the typed [`crate::RepairBatchValidationError`]
    /// identifies which source produced the failure.
    InvalidBatch {
        /// Trusted-boundary validation failure.
        error: crate::RepairBatchValidationError,
    },
    /// The backend stopped without a candidate.
    Timeout,
}

impl LnsRepairStatus {
    /// Captures a post-build status from the exact validated subproblem.
    #[must_use]
    pub fn built(subproblem: &crate::RepairSubproblem, outcome: LnsBuiltRepairStatus) -> Self {
        Self::Built {
            scope: crate::RepairScopeReport::from_subproblem(subproblem),
            outcome,
        }
    }

    /// Stable sink-facing label.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Built { outcome, .. } => outcome.label(),
            Self::BuildFailed { .. } => "build-failed",
        }
    }

    /// Returns the exact validated repair scope, or `None` when construction
    /// failed before a subproblem existed.
    #[must_use]
    pub const fn scope(&self) -> Option<&crate::RepairScopeReport> {
        match self {
            Self::Built { scope, .. } => Some(scope),
            Self::BuildFailed { .. } => None,
        }
    }

    /// Returns the backend outcome when a subproblem was built.
    #[must_use]
    pub const fn built_outcome(&self) -> Option<&LnsBuiltRepairStatus> {
        match self {
            Self::Built { outcome, .. } => Some(outcome),
            Self::BuildFailed { .. } => None,
        }
    }
}

impl LnsBuiltRepairStatus {
    /// Stable sink-facing label.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Repaired => "repaired",
            Self::Infeasible { .. } => "infeasible",
            Self::Unsupported { .. } => "unsupported",
            Self::InvalidBatch { .. } => "invalid-batch",
            Self::Timeout => "timeout",
        }
    }
}

/// Evidence emitted for one LNS iteration.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsIterationReport {
    /// Version of this serialized iteration schema.
    pub schema_version: u32,
    /// Iteration number.
    pub iteration: u64,
    /// Selected neighborhood.
    pub neighborhood: Neighborhood,
    /// Backend name.
    pub backend: String,
    /// Backend capabilities observed before repair.
    pub backend_capabilities: RepairCapabilities,
    /// Score before repair.
    pub pre_repair_score: EvaluatedScore,
    /// Backend repair status.
    pub repair_status: LnsRepairStatus,
    /// Backend-specific deterministic evidence.
    pub backend_evidence: Vec<RepairEvidence>,
    /// Backend-neutral explanation for a failed repair attempt.
    #[serde(default)]
    pub failure_explanation: Option<FailureExplanation>,
    /// Non-authoritative backend score estimate.
    pub repair_score_estimate: Option<MultiLevelScore>,
    /// Domain-owned score after applying a repair assignment.
    pub post_apply_score: Option<EvaluatedScore>,
    /// Difference from pre-repair score to post-apply score.
    pub score_delta: Option<ScoreDelta>,
    /// Checked arithmetic failure while deriving the score delta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score_delta_error: Option<ScoreArithmeticError>,
    /// Candidate-memory evidence, when configured or supplied by the domain.
    #[serde(default)]
    pub memory: Option<LnsMemoryReport>,
    /// Whether the candidate repair was accepted.
    pub accepted: bool,
    /// Acceptance-policy evidence, absent when no repaired candidate existed.
    pub acceptance: Option<MultiLevelAcceptanceReport>,
    /// Repair candidate chosen for this iteration, when one was accepted.
    #[serde(default)]
    pub selected_candidate_id: Option<RepairCandidateId>,
    /// Repair candidate whose trial supplied this iteration's repair evidence,
    /// even when the candidate was rejected.
    #[serde(default)]
    pub representative_candidate_id: Option<RepairCandidateId>,
    /// Candidate-level deterministic evaluation evidence.
    #[serde(default)]
    pub candidate_evaluations: Vec<RepairCandidateEvaluation>,
    /// Exact selected proposal that atomically established a new best, when any.
    pub best_promotion_origin: Option<crate::LnsProposalOriginToken>,
    /// Whether this iteration atomically established a new best state.
    pub best_improved: bool,
    /// Complete-state archive events emitted by this iteration.
    #[serde(default)]
    pub archive_events: Vec<LnsArchiveEvent>,
    /// Best domain-owned score after this iteration.
    pub best_score: EvaluatedScore,
}

/// Machine-checkable report for an LNS run.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsReport {
    /// Version of this serialized run schema.
    pub schema_version: u32,
    /// Fixture or scenario name.
    pub fixture: String,
    /// Deterministic seed.
    pub seed: u64,
    /// Iteration budget supplied to the run.
    pub budget_iterations: u64,
    /// Evidence source category.
    pub evidence_kind: LnsEvidenceKind,
    /// Seed score before LNS.
    pub seed_score: EvaluatedScore,
    /// Latest accepted exploratory score before optional final-state restoration.
    pub latest_accepted_score: EvaluatedScore,
    /// Score left in the mutable domain after applying the final-state policy.
    pub returned_score: EvaluatedScore,
    /// Exact producer-owned origin of the state left in the mutable domain.
    pub returned_state_origin: LnsReturnedStateOrigin,
    /// Best domain-owned score found.
    pub best_score: EvaluatedScore,
    /// Exact proposal that established the terminal best state, when any.
    pub best_origin: Option<crate::LnsProposalOriginToken>,
    /// Final mutable-state policy evidence.
    pub final_state: LnsFinalStateReport,
    /// Complete-state archive evidence.
    pub archive: LnsArchiveReport,
    /// Startup/restart exploration phase evidence.
    #[serde(default)]
    pub exploration_phases: Vec<LnsExplorationPhaseReport>,
    /// Number of accepted repairs.
    pub accepted_count: u64,
    /// Number of rejected repaired candidates.
    pub rejected_count: u64,
    /// Terminal outcome.
    pub outcome: SearchOutcome,
    /// Why the run stopped.
    pub stop_reason: StopReason,
    /// Top diagnostic violations at the final state.
    pub top_violations: Vec<ViolationSummary>,
    /// Per-iteration deterministic evidence.
    pub iterations: Vec<LnsIterationReport>,
    /// Iteration at which ordinary selector eligibility exhausted, when that ended the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_selector_ineligible_iteration: Option<u64>,
    /// Canonical decision evidence, populated only by the evidence-aware frontdoor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_stream: Option<LnsDecisionStream>,
    /// Pre-LNS visit selections, empty when the lifecycle is disabled.
    #[serde(default)]
    pub pre_lns_selections: Vec<crate::PreLnsSelectionRecord>,
    /// Admitted and observed pre-LNS deterministic resources.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_lns_resources: Option<crate::PreLnsResourceLimitsV1>,
}

impl LnsReport {
    /// Decodes only the exact run-report schema implemented by this build.
    pub fn from_json(bytes: &[u8]) -> Result<Self, LnsEnvelopeDecodeError> {
        let value = decode::decode_json_value(bytes, "lns-report")?;
        decode::require_exact_schema(&value, "lns-report", LNS_REPORT_SCHEMA_VERSION)?;
        let archive = value
            .get("archive")
            .ok_or(LnsEnvelopeDecodeError::InvalidSchemaVersion {
                envelope: "lns-archive-report",
                source: LnsSchemaVersionError::Missing,
            })?;
        decode::require_exact_schema(
            archive,
            "lns-archive-report",
            crate::LNS_ARCHIVE_REPORT_SCHEMA_VERSION,
        )?;
        if let Some(stream) = value
            .get("decision_stream")
            .filter(|stream| !stream.is_null())
        {
            decode::require_exact_schema(
                stream,
                "lns-decision-stream",
                crate::LNS_DECISION_STREAM_SCHEMA_VERSION,
            )?;
        }
        if let Some(iterations) = value
            .get("iterations")
            .and_then(serde_json::Value::as_array)
        {
            for iteration in iterations {
                decode::require_exact_schema(
                    iteration,
                    "lns-iteration-report",
                    LNS_ITERATION_REPORT_SCHEMA_VERSION,
                )?;
            }
        }
        let report: Self = decode::decode_json_value_as(value, "lns-report")?;
        if let Some(stream) = report.decision_stream.as_ref() {
            stream.validate().map_err(|source| {
                LnsEnvelopeDecodeError::InvalidDecisionStreamAuthority {
                    source: Box::new(source),
                }
            })?;
        }
        Ok(report)
    }
}
