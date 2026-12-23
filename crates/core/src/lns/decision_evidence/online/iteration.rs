// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Online records emitted by candidate evaluation and selected application.

use super::super::projection::{ProposalProjectionInput, step_identity};
use super::super::proposal_projection::{disposition, proposal_event};
use super::{
    DecisionRecordOrdinal, EvaluatedScore, LnsAppliedStepDisposition, LnsAppliedStepEvent,
    LnsBestPromotionEvent, LnsDecisionEvent, LnsDecisionStreamError, LnsProposalDecisionIdentity,
    LnsProposalOriginToken, LnsStepDecisionEvent, LnsStepDecisionOutcome, LnsStepSelectionReason,
    OnlineDecisionRecorder, PendingPromotion, PendingStep, SearchStateAuthority,
    TrialRollbackTransition,
};
use crate::VisitContinuityViolation;

struct PromotionInput {
    applied: super::AppliedVisit,
    step: super::LnsStepDecisionIdentity,
    selected: LnsProposalDecisionIdentity,
    before_score: EvaluatedScore,
    after_score: EvaluatedScore,
    best_improved: bool,
}

impl OnlineDecisionRecorder {
    #[expect(
        clippy::too_many_arguments,
        reason = "exact step identity stays explicit"
    )]
    pub(super) fn begin_repaired_step(
        &mut self,
        outer_iteration: u64,
        execution: crate::LnsDecisionExecutionContext,
        phase: Option<u64>,
        trajectory: Option<u64>,
        ordinal: u64,
        neighborhood: &crate::Neighborhood,
        operator_action: Option<&crate::LnsOperatorAction>,
        outcome: LnsStepDecisionOutcome,
    ) {
        let identity = step_identity(
            &self.context,
            outer_iteration,
            execution,
            phase,
            trajectory,
            ordinal,
        );
        let Some(source) = self.source_for(execution) else {
            self.fail(LnsDecisionStreamError::continuity(
                VisitContinuityViolation::Unanchored,
            ));
            return;
        };
        self.append(LnsDecisionEvent::StepDecision(Box::new(
            LnsStepDecisionEvent {
                record_ordinal: DecisionRecordOrdinal(0),
                identity: identity.clone(),
                neighborhood: Some(neighborhood.clone()),
                outcome,
            },
        )));
        self.pending_step = Some(PendingStep {
            identity,
            operator_action: operator_action.cloned(),
            source,
            accepted: Vec::new(),
            selected: None,
        });
    }

    pub(super) fn observe_trial_rollback(&mut self, origin: &LnsProposalOriginToken) {
        let Some(source) = self.pending_step.as_ref().map(|step| step.source.clone()) else {
            self.fail(LnsDecisionStreamError::InvalidTrialRollback);
            return;
        };
        if self
            .observed_rollbacks
            .insert(origin.clone(), source)
            .is_some()
        {
            self.fail(LnsDecisionStreamError::InvalidTrialRollback);
        }
    }

    pub(super) fn finalize_proposals(
        &mut self,
        current_score: &EvaluatedScore,
        authoritative_best_score: &EvaluatedScore,
        evaluations: &[crate::RepairCandidateEvaluation],
    ) {
        for evaluation in evaluations {
            self.finalize_proposal(current_score, authoritative_best_score, evaluation);
        }
        if self
            .pending_step
            .as_ref()
            .is_some_and(|step| step.selected.is_none())
        {
            self.pending_step = None;
        }
    }

    fn finalize_proposal(
        &mut self,
        current_score: &EvaluatedScore,
        authoritative_best_score: &EvaluatedScore,
        evaluation: &crate::RepairCandidateEvaluation,
    ) {
        let Some(step) = self.pending_step.as_ref() else {
            self.fail(LnsDecisionStreamError::continuity(
                VisitContinuityViolation::NoPendingStep,
            ));
            return;
        };
        let identity = LnsProposalDecisionIdentity::from_origin(
            self.context.run_id.clone(),
            &evaluation.proposal_origin,
        );
        let terminal_disposition = disposition(evaluation);
        let source = step.source.clone();
        let operator_action = identity
            .producing_operator_visit
            .as_ref()
            .and_then(|visit| match &visit.parent {
                crate::OperatorVisitParentId::Neighborhood { .. } => step.operator_action.as_ref(),
                crate::OperatorVisitParentId::PreLns { .. }
                | crate::OperatorVisitParentId::ProposalRefinement { .. } => None,
            })
            .cloned();
        if identity.step != step.identity {
            let violation = VisitContinuityViolation::StepDiffersFromActiveStep {
                observed: Box::new(identity.step),
                active: Some(Box::new(step.identity.clone())),
            };
            self.fail(LnsDecisionStreamError::continuity(violation));
            return;
        }
        if terminal_disposition != crate::LnsProposalDisposition::Stale {
            let rollback = self.observed_rollbacks.remove(&evaluation.proposal_origin);
            if rollback.as_ref() != Some(&source) {
                self.fail(LnsDecisionStreamError::InvalidTrialRollback);
                return;
            }
            self.append(LnsDecisionEvent::TrialRollbackTransition(Box::new(
                TrialRollbackTransition {
                    record_ordinal: DecisionRecordOrdinal(0),
                    proposal: identity.clone(),
                    source_visit: source.clone(),
                },
            )));
        }
        let mut event = proposal_event(ProposalProjectionInput {
            identity: identity.clone(),
            evaluation,
            operator_action: operator_action.as_ref(),
            current_score,
            best_so_far_before_decision: authoritative_best_score,
            context: &self.context,
        });
        event.source_visit = source;
        self.append(LnsDecisionEvent::ProposalDecision(Box::new(event)));
        if let Some(pending_step) = self.pending_step.as_mut() {
            if terminal_disposition.accepted_set_member() {
                pending_step.accepted.push(identity.clone());
            }
            if terminal_disposition.selected() {
                pending_step.selected = Some(identity);
            }
        }
    }

    pub(super) fn append_selected_application(
        &mut self,
        evaluation: &crate::RepairCandidateEvaluation,
        before_score: &EvaluatedScore,
        after_score: &EvaluatedScore,
        best_improved: bool,
    ) {
        let Some(pending) = self.pending_step.take() else {
            self.fail(LnsDecisionStreamError::continuity(
                VisitContinuityViolation::NoPendingStep,
            ));
            return;
        };
        let step_identity = pending.identity.clone();
        let Some(selected) = pending.selected else {
            self.fail(LnsDecisionStreamError::continuity(
                VisitContinuityViolation::NoSelectedProposal {
                    step: Box::new(step_identity),
                },
            ));
            return;
        };
        let Some(applied) = self.committed.remove(&evaluation.proposal_origin) else {
            self.fail(LnsDecisionStreamError::continuity(
                VisitContinuityViolation::ReservationMissing {
                    origin: Box::new(evaluation.proposal_origin.clone()),
                },
            ));
            return;
        };
        let disposition = match applied.authority {
            SearchStateAuthority::LiveCurrent => LnsAppliedStepDisposition::LiveCommitted,
            SearchStateAuthority::TrajectoryLocal => {
                LnsAppliedStepDisposition::SpeculativeTrajectory
            }
        };
        let step = selected.step.clone();
        if applied.authority == SearchStateAuthority::TrajectoryLocal
            && let (Some(phase), Some(trajectory)) =
                (step.phase_instance_ordinal, step.trajectory_ordinal)
        {
            self.trajectory_visits
                .insert((phase, trajectory), applied.result.clone());
        }
        self.origin_visits
            .insert(evaluation.proposal_origin.clone(), applied.result.clone());
        self.append(LnsDecisionEvent::AppliedStateTransition(Box::new(
            LnsAppliedStepEvent {
                record_ordinal: DecisionRecordOrdinal(0),
                before_visit: applied.before.clone(),
                result_visit: applied.result.clone(),
                step: step.clone(),
                selected_proposal: selected.clone(),
                accepted_proposals: pending.accepted,
                selection_reason: LnsStepSelectionReason::BestAcceptedRepairPoolRank,
                from_fingerprint: evaluation.pre_fingerprint.clone(),
                to_fingerprint: evaluation.post_fingerprint().cloned(),
                current_score_before: before_score.clone(),
                current_score_after: after_score.clone(),
                applied_trajectory_length: step.step_decision_ordinal + 1,
                disposition,
            },
        )));
        self.append_promotion(PromotionInput {
            applied,
            step,
            selected,
            before_score: before_score.clone(),
            after_score: after_score.clone(),
            best_improved,
        });
        if best_improved {
            self.previous_best = Some(after_score.clone());
        }
    }

    fn append_promotion(&mut self, input: PromotionInput) {
        if !input.best_improved {
            return;
        }
        let promotion = PendingPromotion {
            step: input.step.clone(),
            proposal: input.selected,
            previous_best: self.previous_best.clone().unwrap_or(input.before_score),
            promoted_best: input.after_score,
        };
        match input.applied.authority {
            SearchStateAuthority::LiveCurrent => {
                self.append(LnsDecisionEvent::BestPromotion(Box::new(
                    LnsBestPromotionEvent {
                        record_ordinal: DecisionRecordOrdinal(0),
                        causing_visit: input.applied.result,
                        step: promotion.step,
                        causing_proposal: promotion.proposal,
                        previous_best: promotion.previous_best,
                        promoted_best: promotion.promoted_best,
                    },
                )));
            }
            SearchStateAuthority::TrajectoryLocal => {
                if let (Some(phase), Some(trajectory)) = (
                    input.step.phase_instance_ordinal,
                    input.step.trajectory_ordinal,
                ) {
                    self.trajectory_promotions
                        .insert((phase, trajectory), promotion);
                }
            }
        }
    }
}
