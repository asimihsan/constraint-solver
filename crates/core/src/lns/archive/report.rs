// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Public archive report types.

use serde::{Deserialize, Serialize};

use crate::{
    EvaluatedScore, LnsArchiveDiversityKey, LnsProposalOriginToken, RngEvidence, SelectorId,
    StateFingerprint,
};

use super::options::{LnsArchiveInsertionPolicy, LnsArchiveSelectionPolicy};

/// Serialization schema version for [`LnsArchiveReport`].
pub const LNS_ARCHIVE_REPORT_SCHEMA_VERSION: u32 = 5;

/// Archive lifecycle status for one LNS run.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsArchiveStatus {
    /// Archive mode was not requested.
    #[default]
    Disabled,
    /// Archive mode is enabled and can store complete snapshots.
    Enabled,
    /// Archive mode was requested but the domain did not provide snapshots.
    SnapshotUnavailable,
    /// Archive mode was requested but the domain did not provide fingerprints.
    FingerprintUnavailable,
}

impl LnsArchiveStatus {
    /// Stable trace/log label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::Enabled => "enabled",
            Self::SnapshotUnavailable => "snapshot-unavailable",
            Self::FingerprintUnavailable => "fingerprint-unavailable",
        }
    }
}

/// Retention mode used for an insertion or eviction decision.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsArchiveRetentionMode {
    /// Diversity keys were available and influenced retention.
    DiversityPreserved,
    /// Retention fell back to score order because diversity was unavailable.
    ScoreOnlyFallback,
    /// Retention was explicitly configured as score-only.
    ScoreOnly,
}

impl LnsArchiveRetentionMode {
    /// Stable trace/log label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::DiversityPreserved => "diversity-preserved",
            Self::ScoreOnlyFallback => "score-only-fallback",
            Self::ScoreOnly => "score-only",
        }
    }
}

/// Restore outcome for an archive restart attempt.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsArchiveRestoreOutcome {
    /// Restore was not attempted for this event.
    NotAttempted,
    /// The archived state was restored and matched its recorded score.
    Restored,
    /// The domain reported unsupported restore.
    RestoreUnsupported,
    /// The domain rejected the archived snapshot.
    RestoreRejected,
    /// Restore succeeded but the resulting score did not match the entry.
    RestoredScoreMismatch,
    /// The reported score matched but the live fingerprint did not.
    RestoredFingerprintMismatch,
    /// Restoration produced a state that is not model-feasible.
    RestoredModelInfeasible,
    /// No eligible archived entry was available.
    NoEligibleEntry,
}

impl LnsArchiveRestoreOutcome {
    /// Stable trace/log label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::NotAttempted => "not-attempted",
            Self::Restored => "restored",
            Self::RestoreUnsupported => "restore-unsupported",
            Self::RestoreRejected => "restore-rejected",
            Self::RestoredScoreMismatch => "restored-score-mismatch",
            Self::RestoredFingerprintMismatch => "restored-fingerprint-mismatch",
            Self::RestoredModelInfeasible => "restored-model-infeasible",
            Self::NoEligibleEntry => "no-eligible-entry",
        }
    }
}

/// Search intent represented by an archive restart.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsArchiveRestartKind {
    /// Restarted from the best retained archived score.
    Intensification,
    /// Restarted from a non-best retained state to explore another trajectory.
    Diversification,
}

impl LnsArchiveRestartKind {
    /// Stable trace/log label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Intensification => "intensification",
            Self::Diversification => "diversification",
        }
    }
}

/// Archive event category.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsArchiveEventKind {
    /// Archive was requested but disabled because domain support was missing.
    Disabled,
    /// A complete accepted state was inserted.
    Inserted,
    /// A duplicate fingerprint was merged without growing the archive.
    DuplicateMerged,
    /// A retained state was evicted to enforce capacity.
    Evicted,
    /// A restart policy selected an archived state.
    RestartSelected,
    /// A selected archive restore completed or failed.
    RestoreCompleted,
}

impl LnsArchiveEventKind {
    /// Stable trace/log label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::Inserted => "inserted",
            Self::DuplicateMerged => "duplicate-merged",
            Self::Evicted => "evicted",
            Self::RestartSelected => "restart-selected",
            Self::RestoreCompleted => "restore-completed",
        }
    }
}

/// Deterministic reason for a restart selection decision.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsArchiveSelectionReason {
    /// Configured selection policy.
    pub policy: LnsArchiveSelectionPolicy,
    /// Whether this restart intensifies around the best entry or diversifies.
    pub restart_kind: Option<LnsArchiveRestartKind>,
    /// Consecutive non-improving iterations that triggered selection.
    pub non_improving_iterations: u64,
    /// Human-readable but stable reason label.
    pub label: String,
    /// RNG stream evidence for randomized policies.
    pub rng: Option<RngEvidence>,
}

/// One reportable archive entry.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsArchiveEntryReport {
    /// Domain-owned state fingerprint.
    pub fingerprint: StateFingerprint,
    /// Score recorded after domain apply/rescore/gating.
    pub score: EvaluatedScore,
    /// Iteration that accepted this complete state.
    pub accepted_iteration: u64,
    /// Proposal that produced this accepted state, when one directly caused it.
    pub originating_proposal: Option<LnsProposalOriginToken>,
    /// Last iteration that selected this state for restart.
    pub last_selected_iteration: Option<u64>,
    /// Selector ID that produced this state.
    pub source_selector: Option<SelectorId>,
    /// Neighborhood name that produced this state.
    pub source_neighborhood: String,
    /// Optional domain-owned diversity key.
    pub diversity_key: Option<LnsArchiveDiversityKey>,
}

/// One archive event, suitable for reports and observability rows.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsArchiveEvent {
    /// Iteration associated with this archive event.
    pub iteration: u64,
    /// Event category.
    pub kind: LnsArchiveEventKind,
    /// Fingerprint of the entry involved, when available.
    pub fingerprint: Option<StateFingerprint>,
    /// Source accepted iteration for the selected/evicted entry.
    pub source_accepted_iteration: Option<u64>,
    /// Proposal that produced the involved retained state, when known.
    pub entry_originating_proposal: Option<LnsProposalOriginToken>,
    /// Incoming proposal that caused this action, when applicable.
    pub causing_proposal: Option<LnsProposalOriginToken>,
    /// Score attached to the entry involved, when available.
    pub score: Option<EvaluatedScore>,
    /// Archive size after this event.
    pub archive_size: usize,
    /// Archive capacity.
    pub capacity: usize,
    /// Retention mode for insertion/eviction events.
    pub retention: Option<LnsArchiveRetentionMode>,
    /// Restart selection reason.
    pub selection_reason: Option<LnsArchiveSelectionReason>,
    /// Restore outcome.
    pub restore_outcome: Option<LnsArchiveRestoreOutcome>,
}

/// Archive summary delivered to neighborhood selectors as feedback.
///
/// Full archive event rows remain on [`crate::LnsIterationReport`]. Selector
/// feedback gets only the small signal it can act on, so operator adaptation
/// does not need to understand archive reporting internals.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsArchiveFeedback {
    /// Restore outcome observed after this iteration, when a restart was tried.
    pub restore_outcome: Option<LnsArchiveRestoreOutcome>,
}

impl LnsArchiveFeedback {
    /// Builds selector-facing feedback from report archive events.
    #[must_use]
    pub fn from_events(events: &[LnsArchiveEvent]) -> Self {
        let completed = events.iter().rev().find_map(|event| {
            (event.kind == LnsArchiveEventKind::RestoreCompleted)
                .then_some(event.restore_outcome)
                .flatten()
        });
        let fallback = events
            .iter()
            .rev()
            .filter_map(|event| event.restore_outcome)
            .find(|outcome| *outcome != LnsArchiveRestoreOutcome::NotAttempted);
        Self {
            restore_outcome: completed.or(fallback),
        }
    }

    /// Returns whether the iteration restored a complete archived state.
    #[must_use]
    pub const fn restored_state(self) -> bool {
        matches!(
            self.restore_outcome,
            Some(LnsArchiveRestoreOutcome::Restored)
        )
    }
}

/// Aggregate archive report attached to an LNS run.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsArchiveReport {
    /// Serialization schema version.
    pub schema_version: u32,
    /// Archive lifecycle status.
    pub status: LnsArchiveStatus,
    /// Configured capacity.
    pub capacity: usize,
    /// Configured stagnation trigger.
    pub restart_after_non_improving_iterations: u64,
    /// Configured insertion policy.
    pub insertion_policy: LnsArchiveInsertionPolicy,
    /// Configured selection policy.
    pub selection_policy: LnsArchiveSelectionPolicy,
    /// Entries retained when the run stopped.
    pub entries: Vec<LnsArchiveEntryReport>,
}

impl LnsArchiveReport {
    /// Decodes only the exact archive-report schema implemented by this build.
    pub fn from_json(bytes: &[u8]) -> Result<Self, crate::lns::LnsEnvelopeDecodeError> {
        crate::lns::decode_exact_schema(
            bytes,
            "lns-archive-report",
            LNS_ARCHIVE_REPORT_SCHEMA_VERSION,
        )
    }
}

impl Default for LnsArchiveReport {
    fn default() -> Self {
        Self {
            schema_version: LNS_ARCHIVE_REPORT_SCHEMA_VERSION,
            status: LnsArchiveStatus::default(),
            capacity: 0,
            restart_after_non_improving_iterations: 0,
            insertion_policy: LnsArchiveInsertionPolicy::default(),
            selection_policy: LnsArchiveSelectionPolicy::default(),
            entries: Vec::new(),
        }
    }
}
