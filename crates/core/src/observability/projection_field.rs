// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Trace/log field keys and scalar values.

use serde::{Deserialize, Serialize};

/// One typed trace/log field.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct ObservabilityField {
    /// Stable field key.
    pub key: ObservabilityFieldKey,
    /// Scalar field value.
    pub value: ObservabilityFieldValue,
}

impl ObservabilityField {
    /// Creates one typed projection field.
    #[must_use]
    pub const fn new(key: ObservabilityFieldKey, value: ObservabilityFieldValue) -> Self {
        Self { key, value }
    }
}

/// Stable projection field keys.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ObservabilityFieldKey {
    /// Source model name.
    SourceModel,
    /// Fixture or scenario name.
    Fixture,
    /// Backend name.
    Backend,
    /// Target family.
    Target,
    /// Runtime status.
    Status,
    /// Proof status.
    ProofStatus,
    /// Checker status.
    CheckerStatus,
    /// Iteration number.
    Iteration,
    /// Candidate ID.
    CandidateId,
    /// Repair candidate assignment fingerprint.
    AssignmentFingerprint,
    /// Complete domain-state fingerprint.
    StateFingerprint,
    /// Zero-based candidate rank inside a repair pool.
    RepairPoolRank,
    /// Neighborhood or selector label.
    Neighborhood,
    /// Candidate selected flag.
    Selected,
    /// Repair status.
    RepairStatus,
    /// Acceptance decision.
    AcceptanceDecision,
    /// Memory decision.
    MemoryDecision,
    /// Improvement flag.
    Improvement,
    /// Stagnation flag.
    Stagnation,
    /// Consecutive non-improving iteration count.
    NonImprovingIterations,
    /// Target free-entity count selected by LNS difficulty policy.
    TargetFreeEntities,
    /// Destroy severity selected by LNS difficulty policy.
    DestroySeverity,
    /// Actual bounded target-size direction selected by difficulty policy.
    DifficultySizeDirection,
    /// Actual bounded destroy-severity direction selected by difficulty policy.
    DifficultySeverityDirection,
    /// Deterministic repair-budget bump requested by difficulty policy.
    RepairBudgetBump,
    /// Count of typed difficulty adjustment reasons.
    DifficultyReasonCount,
    /// One typed difficulty adjustment reason.
    DifficultyReason,
    /// Candidate count.
    CandidateCount,
    /// Sampled neighborhood count before repair.
    SampledNeighborhoodCount,
    /// Selected sampled-neighborhood count.
    SelectedNeighborhoodCount,
    /// Rejected sampled-neighborhood count.
    RejectedNeighborhoodCount,
    /// Selected sampled-neighborhood stable ID.
    SelectedNeighborhoodSampleId,
    /// Stable adaptive-controller observation ID.
    ControllerObservationId,
    /// Stable controller policy ID.
    ControllerPolicyId,
    /// Stable selected LNS operator/action ID.
    OperatorId,
    /// Stable fingerprint for the visible operator-action set.
    ActionSetFingerprint,
    /// Number of eligible operator actions.
    EligibleActionCount,
    /// Number of ineligible operator actions.
    IneligibleActionCount,
    /// Effective selection probability for the selected action in per-mille.
    SelectedProbabilityPerMille,
    /// Ranker score for the selected neighborhood.
    NeighborhoodRankScore,
    /// Requested repair-candidate count allocated to the selected neighborhood.
    RequestedRepairCandidateCount,
    /// Benchmark case ID.
    CaseId,
    /// Benchmark coverage status.
    CoverageStatus,
    /// Benchmark terminal state.
    TerminalState,
    /// Benchmark expected status.
    ExpectedStatus,
    /// Benchmark observed status.
    ObservedStatus,
    /// Seed-control category.
    SeedControl,
    /// Configured timeout in milliseconds.
    TimeoutMs,
    /// Observed elapsed time in milliseconds.
    ElapsedMs,
    /// Stable search event category.
    SearchEventKind,
    /// Search move key.
    MoveKey,
    /// Self-contained, serialized score observation with its optional role.
    ScoreObservation,
    /// Stable score-schema name.
    ScoreSchema,
    /// Semantic role of the projected score.
    ScoreRole,
    /// Score-schema version.
    ScoreSchemaVersion,
    /// Evaluation status attached to a score observation.
    ScoreEvaluationStatus,
    /// Stable score level identifier.
    ScoreLevelId,
    /// Score value paired with the preceding level identifier.
    ScoreLevelValue,
    /// Final mutable-state policy.
    FinalStatePolicy,
    /// Best-state snapshot availability.
    SnapshotStatus,
    /// Final mutable-state outcome.
    FinalStateOutcome,
    /// Number of dirty regions attached to the event.
    DirtyRegionCount,
    /// Candidate rejection reason.
    RejectionReason,
    /// Archive lifecycle status.
    ArchiveStatus,
    /// Archive event category.
    ArchiveEvent,
    /// Archive size after the event.
    ArchiveSize,
    /// Configured archive capacity.
    ArchiveCapacity,
    /// Archive insertion policy.
    ArchiveInsertionPolicy,
    /// Archive selection policy.
    ArchiveSelectionPolicy,
    /// Archive retention mode.
    ArchiveRetentionMode,
    /// Archive restart intent.
    ArchiveRestartKind,
    /// Archive restore outcome.
    ArchiveRestoreOutcome,
    /// Iteration that originally accepted the archived state.
    SourceIteration,
    /// Deterministic RNG stream.
    RngStream,
    /// Deterministic search note.
    Note,
}

impl ObservabilityFieldKey {
    /// Stable field key used by logs and tracing mirrors.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::SourceModel => "source-model",
            Self::Fixture => "fixture",
            Self::Backend => "backend",
            Self::Target => "target",
            Self::Status => "status",
            Self::ProofStatus => "proof-status",
            Self::CheckerStatus => "checker-status",
            Self::Iteration => "iteration",
            Self::CandidateId => "candidate-id",
            Self::AssignmentFingerprint => "assignment-fingerprint",
            Self::StateFingerprint => "state-fingerprint",
            Self::RepairPoolRank => "repair-pool-rank",
            Self::Neighborhood => "neighborhood",
            Self::Selected => "selected",
            Self::RepairStatus => "repair-status",
            Self::AcceptanceDecision => "acceptance-decision",
            Self::MemoryDecision => "memory-decision",
            Self::Improvement => "improvement",
            Self::Stagnation => "stagnation",
            Self::NonImprovingIterations => "non-improving-iterations",
            Self::TargetFreeEntities => "target-free-entities",
            Self::DestroySeverity => "destroy-severity",
            Self::DifficultySizeDirection => "difficulty-size-direction",
            Self::DifficultySeverityDirection => "difficulty-severity-direction",
            Self::RepairBudgetBump => "repair-budget-bump",
            Self::DifficultyReasonCount => "difficulty-reason-count",
            Self::DifficultyReason => "difficulty-reason",
            Self::CandidateCount => "candidate-count",
            Self::SampledNeighborhoodCount => "sampled-neighborhood-count",
            Self::SelectedNeighborhoodCount => "selected-neighborhood-count",
            Self::RejectedNeighborhoodCount => "rejected-neighborhood-count",
            Self::SelectedNeighborhoodSampleId => "selected-neighborhood-sample-id",
            Self::ControllerObservationId => "controller-observation-id",
            Self::ControllerPolicyId => "controller-policy-id",
            Self::OperatorId => "operator-id",
            Self::ActionSetFingerprint => "action-set-fingerprint",
            Self::EligibleActionCount => "eligible-action-count",
            Self::IneligibleActionCount => "ineligible-action-count",
            Self::SelectedProbabilityPerMille => "selected-probability-per-mille",
            Self::NeighborhoodRankScore => "neighborhood-rank-score",
            Self::RequestedRepairCandidateCount => "requested-repair-candidate-count",
            Self::CaseId => "case-id",
            Self::CoverageStatus => "coverage-status",
            Self::TerminalState => "terminal-state",
            Self::ExpectedStatus => "expected-status",
            Self::ObservedStatus => "observed-status",
            Self::SeedControl => "seed-control",
            Self::TimeoutMs => "timeout-ms",
            Self::ElapsedMs => "elapsed-ms",
            Self::SearchEventKind => "search-event-kind",
            Self::MoveKey => "move-key",
            Self::ScoreObservation => "score-observation",
            Self::ScoreSchema => "score-schema",
            Self::ScoreRole => "score-role",
            Self::ScoreSchemaVersion => "score-schema-version",
            Self::ScoreEvaluationStatus => "score-evaluation-status",
            Self::ScoreLevelId => "score-level-id",
            Self::ScoreLevelValue => "score-level-value",
            Self::FinalStatePolicy => "final-state-policy",
            Self::SnapshotStatus => "snapshot-status",
            Self::FinalStateOutcome => "final-state-outcome",
            Self::DirtyRegionCount => "dirty-region-count",
            Self::RejectionReason => "rejection-reason",
            Self::ArchiveStatus => "archive-status",
            Self::ArchiveEvent => "archive-event",
            Self::ArchiveSize => "archive-size",
            Self::ArchiveCapacity => "archive-capacity",
            Self::ArchiveInsertionPolicy => "archive-insertion-policy",
            Self::ArchiveSelectionPolicy => "archive-selection-policy",
            Self::ArchiveRetentionMode => "archive-retention-mode",
            Self::ArchiveRestartKind => "archive-restart-kind",
            Self::ArchiveRestoreOutcome => "archive-restore-outcome",
            Self::SourceIteration => "source-iteration",
            Self::RngStream => "rng-stream",
            Self::Note => "note",
        }
    }
}

/// Scalar projection field values.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ObservabilityFieldValue {
    /// Boolean value.
    Bool(bool),
    /// Unsigned integer value.
    U64(u64),
    /// Signed integer value.
    I64(i64),
    /// Pointer-sized count.
    Usize(usize),
    /// Text value for sink-facing enum/status labels.
    Text(String),
}

impl ObservabilityFieldValue {
    fn text(value: impl Into<String>) -> Self {
        Self::Text(value.into())
    }

    /// Stable field value used by logs and tracing mirrors.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Bool(value) => value.to_string(),
            Self::U64(value) => value.to_string(),
            Self::I64(value) => value.to_string(),
            Self::Usize(value) => value.to_string(),
            Self::Text(value) => value.clone(),
        }
    }
}

/// Creates one typed projection field.
pub fn field(
    key: ObservabilityFieldKey,
    value: impl Into<ObservabilityFieldValue>,
) -> ObservabilityField {
    ObservabilityField::new(key, value.into())
}

impl From<bool> for ObservabilityFieldValue {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<u64> for ObservabilityFieldValue {
    fn from(value: u64) -> Self {
        Self::U64(value)
    }
}

impl From<i64> for ObservabilityFieldValue {
    fn from(value: i64) -> Self {
        Self::I64(value)
    }
}

impl From<usize> for ObservabilityFieldValue {
    fn from(value: usize) -> Self {
        Self::Usize(value)
    }
}

impl From<&str> for ObservabilityFieldValue {
    fn from(value: &str) -> Self {
        Self::text(value)
    }
}

impl From<String> for ObservabilityFieldValue {
    fn from(value: String) -> Self {
        Self::text(value)
    }
}
