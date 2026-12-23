// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Proposal-local projection helpers kept separate from run correlation.

use super::model::{LnsProposalDecisionEvent, LnsProposalDisposition};
use super::projection::ProposalProjectionInput;
use super::{
    DecisionRecordOrdinal, LnsDecisionEvidenceContext, SearchStateVisitId, SearchStateVisitIdentity,
};
use crate::lns::{RepairCandidateEvaluation, RepairCandidateEvaluationOutcome};

pub(super) fn proposal_event(input: ProposalProjectionInput<'_>) -> LnsProposalDecisionEvent {
    let neighborhood_action = input.operator_action;
    let disposition = disposition(input.evaluation);
    let evaluation = match &input.evaluation.evaluation {
        crate::TrialMeasurement::NotEvaluated => crate::TrialMeasurement::NotEvaluated,
        crate::TrialMeasurement::Refused(refusal) => {
            crate::TrialMeasurement::Refused(refusal.clone())
        }
        crate::TrialMeasurement::Evaluated(measured) => {
            let (objective_bindings, owned_objective_deltas) = measured
                .objective_evidence
                .as_ref()
                .map_or_else(|| (Vec::new(), Vec::new()), objective_projection);
            crate::TrialMeasurement::Evaluated(crate::LnsMeasuredProposalEvaluation {
                post_fingerprint: measured.post_fingerprint.clone(),
                candidate_score: measured.post_apply_score.clone(),
                objective_bindings,
                owned_objective_deltas,
                memory: measured.memory.clone(),
                acceptance: measured.acceptance.clone(),
            })
        }
    };
    LnsProposalDecisionEvent {
        record_ordinal: DecisionRecordOrdinal(0),
        source_visit: visit(input.context, 0),
        identity: input.identity,
        effective_config_id: input.context.effective_config_id.clone(),
        operator_action: neighborhood_action.cloned(),
        pre_fingerprint: input.evaluation.pre_fingerprint.clone(),
        current_score: input.current_score.clone(),
        best_so_far_before_decision: input.best_so_far_before_decision.clone(),
        evaluation,
        accepted_set_member: disposition.accepted_set_member(),
        selected: disposition.selected(),
        disposition,
    }
}

fn objective_projection(
    evidence: &crate::RepairCandidateObjectiveEvidence,
) -> (
    Vec<crate::ObjectiveObservationBinding>,
    Vec<crate::OwnedObjectiveDelta>,
) {
    let mut bindings = vec![binding(
        crate::ObjectiveObservationRole::Current,
        &evidence.current,
    )];
    if let Some(candidate) = evidence.candidate.as_ref() {
        bindings.push(binding(
            crate::ObjectiveObservationRole::Candidate,
            candidate,
        ));
    }
    bindings.push(binding(
        crate::ObjectiveObservationRole::BestSoFar,
        &evidence.best_so_far,
    ));
    (bindings, evidence.owned_deltas.clone())
}

fn binding(
    role: crate::ObjectiveObservationRole,
    snapshot: &crate::ValidatedObjectiveObservationSnapshot,
) -> crate::ObjectiveObservationBinding {
    crate::ObjectiveObservationBinding {
        role,
        snapshot: snapshot.snapshot().clone(),
    }
}

pub(super) fn disposition(evaluation: &RepairCandidateEvaluation) -> LnsProposalDisposition {
    if evaluation.selected() {
        return LnsProposalDisposition::SelectedApplied;
    }
    match evaluation.outcome() {
        RepairCandidateEvaluationOutcome::Refused => LnsProposalDisposition::EvaluationRefused,
        RepairCandidateEvaluationOutcome::RejectedByStaleFingerprint => {
            LnsProposalDisposition::Stale
        }
        RepairCandidateEvaluationOutcome::RejectedByMemory => LnsProposalDisposition::MemoryVetoed,
        RepairCandidateEvaluationOutcome::RejectedByAcceptance => {
            LnsProposalDisposition::AcceptanceRejected
        }
        RepairCandidateEvaluationOutcome::Viable => LnsProposalDisposition::AcceptedUnselected,
    }
}

pub(super) fn visit(
    context: &LnsDecisionEvidenceContext,
    ordinal: u64,
) -> SearchStateVisitIdentity {
    SearchStateVisitIdentity {
        run_id: context.run_id.clone(),
        ordinal: SearchStateVisitId(ordinal),
    }
}
