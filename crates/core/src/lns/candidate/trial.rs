// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Internal LNS repair candidate trial helpers.

#[cfg(test)]
#[path = "trial_tests.rs"]
mod tests;

use crate::{
    EvaluatedScore, LnsProposalOriginToken, StateFingerprint, TrialMeasurement,
    ValidatedObjectiveObservationSnapshot,
    lns::{Neighborhood, objective_evidence::VerifiedTrialRefusal},
    policy::AcceptanceOutcome,
    repair::{RepairCandidate, RepairFingerprintStatus},
};

use super::{
    MeasuredRepairCandidateEvaluation, MeasuredRepairCandidateEvidence, RepairCandidateEvaluation,
    RepairCandidateEvaluationOutcome, apply::RuntimeMeasuredTrial,
};

/// Candidate facts used by the live decision. The legacy row is outbound evidence.
pub(super) struct TrialEvaluation {
    neighborhood: Neighborhood,
    candidate: RepairCandidate,
    proposal_origin: LnsProposalOriginToken,
    fingerprint_status: RepairFingerprintStatus,
    pre_fingerprint: Option<StateFingerprint>,
    measurement: RuntimeTrialMeasurement,
}

#[expect(
    clippy::large_enum_variant,
    reason = "the measured payload was already inline and stays allocation-free in the trial pool"
)]
enum RuntimeTrialMeasurement {
    Stale,
    Measured(RuntimeMeasuredTrial),
    Refused(VerifiedTrialRefusal),
}

impl TrialEvaluation {
    pub(super) const fn stale(
        neighborhood: Neighborhood,
        candidate: RepairCandidate,
        proposal_origin: LnsProposalOriginToken,
        pre_fingerprint: Option<StateFingerprint>,
        stale_candidate: StateFingerprint,
        stale_current: StateFingerprint,
    ) -> Self {
        Self {
            neighborhood,
            candidate,
            proposal_origin,
            fingerprint_status: RepairFingerprintStatus::Stale {
                candidate: stale_candidate,
                current: stale_current,
            },
            pre_fingerprint,
            measurement: RuntimeTrialMeasurement::Stale,
        }
    }

    pub(super) const fn refused(
        neighborhood: Neighborhood,
        candidate: RepairCandidate,
        proposal_origin: LnsProposalOriginToken,
        fingerprint_status: RepairFingerprintStatus,
        pre_fingerprint: Option<StateFingerprint>,
        refusal: VerifiedTrialRefusal,
    ) -> Self {
        Self {
            neighborhood,
            candidate,
            proposal_origin,
            fingerprint_status,
            pre_fingerprint,
            measurement: RuntimeTrialMeasurement::Refused(refusal),
        }
    }

    pub(super) const fn measured(
        neighborhood: Neighborhood,
        candidate: RepairCandidate,
        proposal_origin: LnsProposalOriginToken,
        fingerprint_status: RepairFingerprintStatus,
        pre_fingerprint: Option<StateFingerprint>,
        measurement: RuntimeMeasuredTrial,
    ) -> Self {
        Self {
            neighborhood,
            candidate,
            proposal_origin,
            fingerprint_status,
            pre_fingerprint,
            measurement: RuntimeTrialMeasurement::Measured(measurement),
        }
    }

    pub(super) const fn candidate(&self) -> &RepairCandidate {
        &self.candidate
    }

    pub(super) const fn proposal_origin(&self) -> &LnsProposalOriginToken {
        &self.proposal_origin
    }

    pub(super) const fn facts(&self) -> Option<&MeasuredRepairCandidateEvidence> {
        match &self.measurement {
            RuntimeTrialMeasurement::Measured(measured) => Some(measured.facts()),
            RuntimeTrialMeasurement::Stale | RuntimeTrialMeasurement::Refused(_) => None,
        }
    }

    pub(super) fn expected_snapshot(&self) -> Option<&ValidatedObjectiveObservationSnapshot> {
        match &self.measurement {
            RuntimeTrialMeasurement::Measured(measured) => {
                measured.objective_evidence()?.candidate.as_ref()
            }
            RuntimeTrialMeasurement::Stale | RuntimeTrialMeasurement::Refused(_) => None,
        }
    }

    pub(super) fn outcome(&self) -> RepairCandidateEvaluationOutcome {
        match &self.measurement {
            RuntimeTrialMeasurement::Stale => {
                RepairCandidateEvaluationOutcome::RejectedByStaleFingerprint
            }
            RuntimeTrialMeasurement::Refused(_) => RepairCandidateEvaluationOutcome::Refused,
            RuntimeTrialMeasurement::Measured(measured) => {
                RepairCandidateEvaluationOutcome::from_measured_outcome(measured.facts().outcome)
            }
        }
    }

    pub(super) fn viable(&self) -> bool {
        self.outcome() == RepairCandidateEvaluationOutcome::Viable
    }

    pub(super) fn rejected(&self) -> bool {
        !self.viable()
    }

    pub(super) fn mark_selected(&mut self) {
        if let RuntimeTrialMeasurement::Measured(measured) = &mut self.measurement {
            measured.mark_selected();
        }
    }

    pub(super) fn tabu_keys(&self) -> &[crate::TabuKey] {
        self.facts()
            .and_then(|facts| facts.memory.as_ref())
            .and_then(|memory| memory.tabu.as_ref())
            .map_or(&[], |tabu| tabu.keys.as_slice())
    }

    fn post_apply_score(&self) -> Option<&EvaluatedScore> {
        self.facts().map(|facts| &facts.post_apply_score)
    }

    fn acceptance_rank(&self) -> u8 {
        match self
            .facts()
            .and_then(|facts| facts.acceptance.as_ref())
            .map(|report| report.outcome)
        {
            Some(AcceptanceOutcome::AcceptedImprovement) => 0,
            Some(AcceptanceOutcome::AcceptedNonImprovement) => 1,
            Some(AcceptanceOutcome::Rejected) | None => 2,
        }
    }

    pub(super) fn project_legacy(&self) -> RepairCandidateEvaluation {
        let candidate = &self.candidate;
        let evaluation = match &self.measurement {
            RuntimeTrialMeasurement::Stale => TrialMeasurement::NotEvaluated,
            RuntimeTrialMeasurement::Refused(refusal) => {
                TrialMeasurement::Refused(refusal.evidence().clone())
            }
            RuntimeTrialMeasurement::Measured(measured) => {
                TrialMeasurement::Evaluated(project_measured(measured))
            }
        };
        RepairCandidateEvaluation {
            proposal_origin: self.proposal_origin.clone(),
            candidate_id: candidate.id.clone(),
            assignment_fingerprint: candidate.assignment_fingerprint.clone(),
            source: candidate.source.clone(),
            repair_pool_rank: candidate.repair_pool_rank,
            backend_evidence: candidate.evidence.clone(),
            repair_score_estimate: candidate.score_estimate.clone(),
            ignored_assignment_count: candidate.ignored_assignment_count,
            scoped_assignment_size: candidate.assignment.len(),
            fingerprint_status: self.fingerprint_status.clone(),
            pre_fingerprint: self.pre_fingerprint.clone(),
            evaluation,
        }
    }
}

fn project_measured(measured: &RuntimeMeasuredTrial) -> MeasuredRepairCandidateEvaluation {
    let MeasuredRepairCandidateEvidence {
        post_fingerprint,
        post_apply_score,
        score_delta,
        score_delta_error,
        memory,
        acceptance,
        outcome,
        selected,
    } = measured.facts();
    MeasuredRepairCandidateEvaluation {
        post_fingerprint: post_fingerprint.clone(),
        post_apply_score: post_apply_score.clone(),
        score_delta: score_delta.clone(),
        score_delta_error: score_delta_error.clone(),
        memory: memory.clone(),
        acceptance: acceptance.clone(),
        outcome: *outcome,
        selected: *selected,
        objective_evidence: measured.objective_evidence().cloned(),
    }
}

pub(super) fn compare_candidate_rank(
    left: &TrialEvaluation,
    right: &TrialEvaluation,
) -> std::cmp::Ordering {
    (
        left.acceptance_rank(),
        left.post_apply_score().map(|score| score.score.values()),
        left.neighborhood.name.as_str(),
        left.candidate.id.as_str(),
    )
        .cmp(&(
            right.acceptance_rank(),
            right.post_apply_score().map(|score| score.score.values()),
            right.neighborhood.name.as_str(),
            right.candidate.id.as_str(),
        ))
}

pub(super) fn compare_rejected_candidate_rank(
    left: &TrialEvaluation,
    right: &TrialEvaluation,
) -> std::cmp::Ordering {
    (
        rejected_outcome_rank(left.outcome()),
        left.post_apply_score().map(|score| score.score.values()),
        left.neighborhood.name.as_str(),
        left.candidate.id.as_str(),
    )
        .cmp(&(
            rejected_outcome_rank(right.outcome()),
            right.post_apply_score().map(|score| score.score.values()),
            right.neighborhood.name.as_str(),
            right.candidate.id.as_str(),
        ))
}

const fn rejected_outcome_rank(outcome: RepairCandidateEvaluationOutcome) -> u8 {
    match outcome {
        RepairCandidateEvaluationOutcome::RejectedByMemory => 0,
        RepairCandidateEvaluationOutcome::RejectedByAcceptance => 1,
        RepairCandidateEvaluationOutcome::RejectedByStaleFingerprint => 2,
        RepairCandidateEvaluationOutcome::Refused => 3,
        RepairCandidateEvaluationOutcome::Viable => 4,
    }
}
