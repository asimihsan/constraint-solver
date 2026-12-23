// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Proposal dispositions and application authority.

use serde::{Deserialize, Serialize};

use crate::{
    EvaluatedScore, MultiLevelAcceptanceReport, StateFingerprint,
    lns::{LnsArchiveEvent, LnsMemoryReport},
};

use super::super::lifecycle_model::{DecisionRecordOrdinal, SearchStateVisitIdentity};
use super::LnsProposalDecisionIdentity;

/// Terminal disposition for a concrete proposal.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsProposalDisposition {
    /// Source state no longer matched current state.
    Stale,
    /// The applied trial was refused without a score or objective measurement.
    EvaluationRefused,
    /// Search memory vetoed the proposal.
    MemoryVetoed,
    /// Trajectory acceptance rejected the proposal.
    AcceptanceRejected,
    /// Proposal was accepted but not selected.
    AcceptedUnselected,
    /// Proposal was accepted, selected, and applied.
    SelectedApplied,
}

impl LnsProposalDisposition {
    /// Whether this disposition belongs to the accepted proposal set.
    pub const fn accepted_set_member(self) -> bool {
        matches!(self, Self::AcceptedUnselected | Self::SelectedApplied)
    }

    /// Whether this disposition selected and applied the proposal.
    pub const fn selected(self) -> bool {
        matches!(self, Self::SelectedApplied)
    }
}

/// Whether an applied proposal changed scratch or live current state.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsAppliedStepDisposition {
    /// Applied only to exploration scratch state.
    SpeculativeTrajectory,
    /// Applied directly to live current state.
    LiveCommitted,
}

impl LnsAppliedStepDisposition {
    /// Which state authority this disposition advances.
    #[must_use]
    pub const fn authority(self) -> super::super::lifecycle_model::SearchStateAuthority {
        match self {
            Self::SpeculativeTrajectory => {
                super::super::lifecycle_model::SearchStateAuthority::TrajectoryLocal
            }
            Self::LiveCommitted => super::super::lifecycle_model::SearchStateAuthority::LiveCurrent,
        }
    }
}

/// Typed selection/tie-break policy that chose an applied proposal.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsStepSelectionReason {
    /// Lowest domain-rescored accepted proposal, then stable repair-pool rank.
    BestAcceptedRepairPoolRank,
}

/// Complete final decision for one concrete repaired proposal.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LnsProposalDecisionEvent {
    /// Gap-free online record ordinal.
    pub record_ordinal: DecisionRecordOrdinal,
    /// Searchable state against which this proposal was generated.
    pub source_visit: SearchStateVisitIdentity,
    /// Canonical proposal identity.
    pub identity: LnsProposalDecisionIdentity,
    /// Caller-owned effective-configuration identity.
    pub effective_config_id: String,
    /// Complete typed action retained for exact producer/action joins.
    pub operator_action: Option<crate::LnsOperatorAction>,
    /// State fingerprint before trial application.
    pub pre_fingerprint: Option<StateFingerprint>,
    /// Current/reference score at proposal generation.
    pub current_score: EvaluatedScore,
    /// Acceptance-state best immediately before this proposal decision.
    pub best_so_far_before_decision: EvaluatedScore,
    /// One closed outcome owns every fact that requires a measured candidate.
    pub evaluation: crate::TrialMeasurement<LnsMeasuredProposalEvaluation>,
    /// Whether the proposal entered the accepted set.
    pub accepted_set_member: bool,
    /// Whether step selection chose this proposal.
    pub selected: bool,
    /// Final proposal disposition.
    pub disposition: LnsProposalDisposition,
}

/// Score, objective and decision facts from one measured proposal.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LnsMeasuredProposalEvaluation {
    /// State fingerprint of the successfully measured trial.
    pub post_fingerprint: Option<StateFingerprint>,
    /// Authoritative candidate score. Feasibility status derives from this score.
    pub candidate_score: EvaluatedScore,
    /// Exact role bindings when objective capture is enabled.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objective_bindings: Vec<crate::ObjectiveObservationBinding>,
    /// Once-computed candidate-minus-current movement owned by this action.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub owned_objective_deltas: Vec<crate::OwnedObjectiveDelta>,
    /// Typed memory decision after measurement.
    pub memory: Option<LnsMemoryReport>,
    /// Typed acceptance decision after measurement.
    pub acceptance: Option<MultiLevelAcceptanceReport>,
}

/// Archive action correlated to its exact originating proposal when known.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsArchiveDecisionEvent {
    /// Gap-free online record ordinal.
    pub record_ordinal: DecisionRecordOrdinal,
    /// Searchable visit from which the involved entry originated, when known.
    pub origin_visit: Option<SearchStateVisitIdentity>,
    /// Existing authoritative archive action.
    pub action: LnsArchiveEvent,
    /// Exact proposal that created the involved entry, when known.
    pub entry_originating_proposal: Option<LnsProposalDecisionIdentity>,
    /// Exact incoming proposal that caused the action, when applicable.
    pub causing_proposal: Option<LnsProposalDecisionIdentity>,
}
