// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Serialized evidence for LNS repair candidate trials.

use serde::{Deserialize, Serialize};

use crate::LnsProposalOriginToken;
use crate::{
    EvaluatedScore, MultiLevelScore, RepairAssignmentFingerprint, RepairCandidateId,
    RepairEvidence, ScoreArithmeticError, StateFingerprint, ValidatedObjectiveObservationSnapshot,
    lns::{LnsMemoryReport, ScoreDelta},
    policy::MultiLevelAcceptanceReport,
    repair::{RepairFingerprintStatus, RepairSource},
};

/// Internal objective authority retained until proposal-decision projection.
#[doc(hidden)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RepairCandidateObjectiveEvidence {
    /// Current pair at proposal generation.
    pub current: ValidatedObjectiveObservationSnapshot,
    /// Candidate pair, absent only for a stale proposal.
    pub candidate: Option<ValidatedObjectiveObservationSnapshot>,
    /// Best-so-far pair immediately before the proposal decision.
    pub best_so_far: ValidatedObjectiveObservationSnapshot,
    /// Exact once-computed movement owned by the proposal action.
    pub owned_deltas: Vec<crate::OwnedObjectiveDelta>,
}

/// Outcome for one repair candidate evaluation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RepairCandidateEvaluationOutcome {
    /// Candidate passed stale, memory, and acceptance checks.
    Viable,
    /// Candidate was rejected before application because its source fingerprint
    /// did not match the current state.
    RejectedByStaleFingerprint,
    /// Candidate was rejected by repeat-state or tabu memory.
    RejectedByMemory,
    /// Candidate was rejected by the acceptance policy.
    RejectedByAcceptance,
    /// The applied trial was not measured because the domain explicitly refused it.
    Refused,
}

/// Decision outcome available only after an authoritative trial measurement.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MeasuredRepairCandidateOutcome {
    /// Candidate passed memory and acceptance checks.
    Viable,
    /// Candidate was rejected by repeat-state or tabu memory.
    RejectedByMemory,
    /// Candidate was rejected by the acceptance policy.
    RejectedByAcceptance,
}

impl RepairCandidateEvaluationOutcome {
    /// One outcome rule shared by runtime measurements and transport projections.
    pub(crate) fn from_measurement<M>(
        measurement: &crate::TrialMeasurement<M>,
        measured_outcome: impl FnOnce(&M) -> MeasuredRepairCandidateOutcome,
    ) -> Self {
        match measurement {
            crate::TrialMeasurement::NotEvaluated => Self::RejectedByStaleFingerprint,
            crate::TrialMeasurement::Refused(_) => Self::Refused,
            crate::TrialMeasurement::Evaluated(measured) => {
                Self::from_measured_outcome(measured_outcome(measured))
            }
        }
    }

    pub(super) const fn from_measured_outcome(outcome: MeasuredRepairCandidateOutcome) -> Self {
        match outcome {
            MeasuredRepairCandidateOutcome::Viable => Self::Viable,
            MeasuredRepairCandidateOutcome::RejectedByMemory => Self::RejectedByMemory,
            MeasuredRepairCandidateOutcome::RejectedByAcceptance => Self::RejectedByAcceptance,
        }
    }
}

/// All score-dependent state from one successfully measured repair candidate.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasuredRepairCandidateEvaluation {
    /// Domain fingerprint of the measured state, when available.
    pub post_fingerprint: Option<StateFingerprint>,
    /// Authoritative domain score, including genuinely measured hard invalidity.
    pub post_apply_score: EvaluatedScore,
    /// Exact measured movement from the current score.
    pub score_delta: Option<ScoreDelta>,
    /// Checked arithmetic failure while deriving the score delta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score_delta_error: Option<ScoreArithmeticError>,
    /// Non-mutating memory decision for this measured candidate.
    pub memory: Option<LnsMemoryReport>,
    /// Non-mutating acceptance decision for this measured candidate.
    pub acceptance: Option<MultiLevelAcceptanceReport>,
    /// Memory/acceptance outcome following successful measurement.
    pub outcome: MeasuredRepairCandidateOutcome,
    /// Whether this measured candidate was selected for commit.
    pub selected: bool,
    /// Exact objective snapshot and attribution from this same measurement.
    #[doc(hidden)]
    #[serde(skip)]
    pub objective_evidence: Option<RepairCandidateObjectiveEvidence>,
}

/// Serializable facts from a measured candidate, without runtime objective authority.
///
/// Every field participates in serialization and equality. The type cannot retain
/// the snapshot authority that the runtime candidate uses before decision projection.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasuredRepairCandidateEvidence {
    /// Domain fingerprint of the measured state, when available.
    pub post_fingerprint: Option<crate::StateFingerprint>,
    /// Authoritative score of the measured trial.
    pub post_apply_score: EvaluatedScore,
    /// Exact measured movement from the current score.
    pub score_delta: Option<crate::ScoreDelta>,
    /// Checked arithmetic failure deriving score movement, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score_delta_error: Option<crate::ScoreArithmeticError>,
    /// Non-mutating memory decision after measurement.
    pub memory: Option<crate::LnsMemoryReport>,
    /// Non-mutating acceptance decision after measurement.
    pub acceptance: Option<crate::MultiLevelAcceptanceReport>,
    /// Measured memory/acceptance outcome.
    pub outcome: crate::MeasuredRepairCandidateOutcome,
    /// Whether this measured candidate was selected for commit.
    pub selected: bool,
}

impl From<&crate::MeasuredRepairCandidateEvaluation> for MeasuredRepairCandidateEvidence {
    fn from(measured: &crate::MeasuredRepairCandidateEvaluation) -> Self {
        let crate::MeasuredRepairCandidateEvaluation {
            post_fingerprint,
            post_apply_score,
            score_delta,
            score_delta_error,
            memory,
            acceptance,
            outcome,
            selected,
            objective_evidence: _runtime_objective_evidence,
        } = measured;
        Self {
            post_fingerprint: post_fingerprint.clone(),
            post_apply_score: post_apply_score.clone(),
            score_delta: score_delta.clone(),
            score_delta_error: score_delta_error.clone(),
            memory: memory.clone(),
            acceptance: acceptance.clone(),
            outcome: *outcome,
            selected: *selected,
        }
    }
}

impl crate::TrialMeasurement<MeasuredRepairCandidateEvaluation> {
    /// Projects the complete trial into serializable evidence without runtime
    /// snapshot authority. Refused and unattempted trials retain their distinct arms.
    #[must_use]
    pub fn to_evidence(&self) -> crate::TrialMeasurement<MeasuredRepairCandidateEvidence> {
        match self {
            Self::NotEvaluated => crate::TrialMeasurement::NotEvaluated,
            Self::Refused(refusal) => crate::TrialMeasurement::Refused(refusal.clone()),
            Self::Evaluated(measured) => crate::TrialMeasurement::Evaluated(measured.into()),
        }
    }
}

impl crate::TrialMeasurement<MeasuredRepairCandidateEvidence> {
    /// Derives the public outcome using the same rule as the runtime candidate.
    #[must_use]
    pub fn outcome(&self) -> RepairCandidateEvaluationOutcome {
        RepairCandidateEvaluationOutcome::from_measurement(self, |measured| measured.outcome)
    }
}

/// Deterministic evidence for one LNS repair candidate.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepairCandidateEvaluation {
    /// Exact solver-owned identity assigned at evaluation time.
    pub proposal_origin: LnsProposalOriginToken,
    /// Stable candidate ID.
    pub candidate_id: RepairCandidateId,
    /// Fingerprint of the scoped assignment applied during this trial.
    pub assignment_fingerprint: RepairAssignmentFingerprint,
    /// Candidate source metadata.
    pub source: RepairSource,
    /// Zero-based backend rank inside the repair pool.
    pub repair_pool_rank: u64,
    /// Candidate-level backend and assembly evidence.
    pub backend_evidence: Vec<RepairEvidence>,
    /// Non-authoritative backend score estimate.
    pub repair_score_estimate: Option<MultiLevelScore>,
    /// Assignments removed before domain application.
    pub ignored_assignment_count: usize,
    /// Assignments retained for domain application after repair scoping.
    #[serde(default)]
    pub scoped_assignment_size: usize,
    /// Candidate source fingerprint comparison against the current state.
    pub fingerprint_status: RepairFingerprintStatus,
    /// Domain fingerprint before applying the candidate, when available.
    pub pre_fingerprint: Option<StateFingerprint>,
    /// One closed measurement outcome owns every dependent score/decision field.
    pub evaluation: crate::TrialMeasurement<MeasuredRepairCandidateEvaluation>,
}

impl RepairCandidateEvaluation {
    /// Authoritative measured score; absent for stale and refused proposals.
    #[must_use]
    pub fn post_apply_score(&self) -> Option<&EvaluatedScore> {
        self.evaluation
            .measured()
            .map(|measured| &measured.post_apply_score)
    }

    /// Measured state fingerprint, when retained.
    #[must_use]
    pub fn post_fingerprint(&self) -> Option<&StateFingerprint> {
        self.evaluation.measured()?.post_fingerprint.as_ref()
    }

    /// Exact measured score delta, when arithmetic succeeded.
    #[must_use]
    pub fn score_delta(&self) -> Option<&ScoreDelta> {
        self.evaluation.measured()?.score_delta.as_ref()
    }

    /// Checked score-delta arithmetic failure, when any.
    #[must_use]
    pub fn score_delta_error(&self) -> Option<&ScoreArithmeticError> {
        self.evaluation.measured()?.score_delta_error.as_ref()
    }

    /// Memory evidence exists only after measurement.
    #[must_use]
    pub fn memory(&self) -> Option<&LnsMemoryReport> {
        self.evaluation.measured()?.memory.as_ref()
    }

    /// Acceptance evidence exists only after measurement.
    #[must_use]
    pub fn acceptance(&self) -> Option<&MultiLevelAcceptanceReport> {
        self.evaluation.measured()?.acceptance.as_ref()
    }

    /// Complete objective bindings from this exact successful measurement.
    #[must_use]
    pub fn objective_evidence(&self) -> Option<&RepairCandidateObjectiveEvidence> {
        self.evaluation.measured()?.objective_evidence.as_ref()
    }

    /// The original cause of an attempted but unmeasured trial.
    #[must_use]
    pub const fn refusal(&self) -> Option<&crate::TrialRefusalEvidence> {
        self.evaluation.refusal()
    }

    /// Whether this candidate was both measured and selected for commit.
    #[must_use]
    pub fn selected(&self) -> bool {
        self.evaluation
            .measured()
            .is_some_and(|measured| measured.selected)
    }

    /// Derives the public outcome from the sole measurement authority.
    #[must_use]
    pub fn outcome(&self) -> RepairCandidateEvaluationOutcome {
        RepairCandidateEvaluationOutcome::from_measurement(&self.evaluation, |measured| {
            measured.outcome
        })
    }
}
