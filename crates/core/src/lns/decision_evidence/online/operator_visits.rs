// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Online operator-selection visit production.

use super::{
    DecisionRecordOrdinal, LnsDecisionEvent, LnsStepDecisionEvent, OnlineDecisionRecorder,
};
use crate::{
    OPERATOR_VISIT_EVENT_SCHEMA_VERSION, OperatorSelectionAttemptOutcomeDraft,
    OperatorSelectionTranscript, OperatorVisitEvent, OperatorVisitId, OperatorVisitOutcome,
    OperatorVisitParent, SearchOperatorRole,
};

impl OnlineDecisionRecorder {
    pub(super) fn append_refinement_visits(&mut self, visits: &[crate::ProposalRefinementVisit]) {
        for visit in visits {
            self.pending_refinement_nodes
                .extend(visit.realized_outputs.iter().cloned());
            self.pending_unchanged_refinement_outputs
                .extend(visit.unchanged_outputs.iter().cloned());
            self.append(LnsDecisionEvent::OperatorVisit(Box::new(
                OperatorVisitEvent {
                    schema_version: OPERATOR_VISIT_EVENT_SCHEMA_VERSION,
                    record_ordinal: DecisionRecordOrdinal(0),
                    id: visit.id.clone(),
                    role: SearchOperatorRole::ProposalRefinement,
                    parent: visit.parent.clone(),
                    outcome: visit.outcome.clone(),
                    domain_evidence: visit.domain_evidence.clone(),
                    pre_lns_work: None,
                    refinement_work: Some(visit.work.clone()),
                },
            )));
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the exact selection-step identity remains explicit"
    )]
    pub(super) fn append_operator_transcript(
        &mut self,
        outer_iteration: u64,
        execution: crate::LnsDecisionExecutionContext,
        phase: Option<u64>,
        trajectory: Option<u64>,
        step_ordinal: u64,
        transcript: &OperatorSelectionTranscript,
    ) -> Vec<crate::PendingNeighborhoodOperatorVisit> {
        if transcript.selection_ordinal != self.next_selection_ordinal {
            self.fail(crate::LnsDecisionStreamError::InvalidOperatorSelectionTranscript);
            return Vec::new();
        }
        let Some(next_selection_ordinal) = self.next_selection_ordinal.checked_add(1) else {
            self.fail(crate::LnsDecisionStreamError::IdentityIntegerOverflow);
            return Vec::new();
        };
        self.next_selection_ordinal = next_selection_ordinal;
        if !self.validate_transcript_domain_evidence(transcript) {
            return Vec::new();
        }
        let identity = super::step_identity(
            &self.context,
            outer_iteration,
            execution,
            phase,
            trajectory,
            step_ordinal,
        );
        let Some(source_visit) = self.source_for(execution) else {
            self.fail(crate::LnsDecisionStreamError::continuity(
                crate::VisitContinuityViolation::Unanchored,
            ));
            return Vec::new();
        };
        let has_selected = transcript_has_selected(transcript);
        let all_ineligible = transcript_all_ineligible(transcript);
        let synthetic_step =
            !matches!(execution, crate::LnsDecisionExecutionContext::Ordinary) || !has_selected;
        if synthetic_step {
            self.append(LnsDecisionEvent::StepDecision(Box::new(
                LnsStepDecisionEvent {
                    record_ordinal: DecisionRecordOrdinal(0),
                    identity: identity.clone(),
                    neighborhood: None,
                    outcome: if all_ineligible {
                        crate::LnsStepDecisionOutcome::Ineligible
                    } else if has_selected {
                        crate::LnsStepDecisionOutcome::OperatorVisitsEvaluated
                    } else {
                        crate::LnsStepDecisionOutcome::NoOperatorProposal
                    },
                },
            )));
        }
        let deferred = if synthetic_step {
            Vec::new()
        } else {
            nonselected_attempts(transcript)
        };
        let mut selected = Vec::new();
        for attempt in &transcript.attempts {
            if matches!(
                attempt.outcome,
                OperatorSelectionAttemptOutcomeDraft::Selected
            ) {
                selected.push(crate::PendingNeighborhoodOperatorVisit {
                    step: identity.clone(),
                    preceding_attempts: deferred.clone(),
                    occurrence: attempt.occurrence.clone(),
                    selection_record: attempt.selection_record.clone(),
                    action: attempt.action.clone(),
                    source_visit: source_visit.clone(),
                    domain_evidence: attempt.domain_evidence.clone(),
                });
                continue;
            }
            if !synthetic_step {
                continue;
            }
            let parent = OperatorVisitParent::Neighborhood {
                step: identity.clone(),
                occurrence: attempt.occurrence.clone(),
                selection_record: Box::new(attempt.selection_record.clone()),
                action: Box::new(attempt.action.clone()),
                source_visit: source_visit.clone(),
            };
            let id = OperatorVisitId {
                run_id: self.context.run_id.clone(),
                parent: parent.parent_id(),
                parent_visit_ordinal: 0,
            };
            self.append(LnsDecisionEvent::OperatorVisit(Box::new(
                OperatorVisitEvent {
                    schema_version: OPERATOR_VISIT_EVENT_SCHEMA_VERSION,
                    record_ordinal: DecisionRecordOrdinal(0),
                    id,
                    role: SearchOperatorRole::NeighborhoodRepair,
                    parent,
                    outcome: visit_outcome(attempt.outcome),
                    domain_evidence: attempt.domain_evidence.clone(),
                    pre_lns_work: None,
                    refinement_work: None,
                },
            )));
        }
        selected
    }

    fn validate_transcript_domain_evidence(
        &mut self,
        transcript: &OperatorSelectionTranscript,
    ) -> bool {
        for attempt in &transcript.attempts {
            if let Err(source) =
                crate::lns::decision_evidence::operator_visit::validate_domain_evidence_refs(
                    &attempt.domain_evidence,
                    &self.evidence_policy,
                )
            {
                self.fail(crate::LnsDecisionStreamError::InvalidOperatorVisit { source });
                return false;
            }
        }
        true
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the exact producing-step identity remains explicit"
    )]
    pub(super) fn finalize_operator_visit(
        &mut self,
        _outer_iteration: u64,
        _execution: crate::LnsDecisionExecutionContext,
        _phase: Option<u64>,
        _trajectory: Option<u64>,
        _step_ordinal: u64,
        visit: &crate::PendingNeighborhoodOperatorVisit,
        outcome: OperatorVisitOutcome,
    ) -> OperatorVisitId {
        let step = visit.step.clone();
        for attempt in &visit.preceding_attempts {
            let parent = OperatorVisitParent::Neighborhood {
                step: step.clone(),
                occurrence: attempt.occurrence.clone(),
                selection_record: Box::new(attempt.selection_record.clone()),
                action: Box::new(attempt.action.clone()),
                source_visit: visit.source_visit.clone(),
            };
            let id = OperatorVisitId {
                run_id: self.context.run_id.clone(),
                parent: parent.parent_id(),
                parent_visit_ordinal: 0,
            };
            self.append(LnsDecisionEvent::OperatorVisit(Box::new(
                OperatorVisitEvent {
                    schema_version: OPERATOR_VISIT_EVENT_SCHEMA_VERSION,
                    record_ordinal: DecisionRecordOrdinal(0),
                    id,
                    role: SearchOperatorRole::NeighborhoodRepair,
                    parent,
                    outcome: visit_outcome(attempt.outcome),
                    domain_evidence: attempt.domain_evidence.clone(),
                    pre_lns_work: None,
                    refinement_work: None,
                },
            )));
        }
        let parent = OperatorVisitParent::Neighborhood {
            step,
            occurrence: visit.occurrence.clone(),
            selection_record: Box::new(visit.selection_record.clone()),
            action: Box::new(visit.action.clone()),
            source_visit: visit.source_visit.clone(),
        };
        let id = OperatorVisitId {
            run_id: self.context.run_id.clone(),
            parent: parent.parent_id(),
            parent_visit_ordinal: 0,
        };
        self.append(LnsDecisionEvent::OperatorVisit(Box::new(
            OperatorVisitEvent {
                schema_version: OPERATOR_VISIT_EVENT_SCHEMA_VERSION,
                record_ordinal: DecisionRecordOrdinal(0),
                id: id.clone(),
                role: SearchOperatorRole::NeighborhoodRepair,
                parent,
                outcome,
                domain_evidence: visit.domain_evidence.clone(),
                pre_lns_work: None,
                refinement_work: None,
            },
        )));
        id
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the exact synthetic sweep-step identity remains explicit"
    )]
    pub(super) fn append_exhausted_operator_visit(
        &mut self,
        _outer_iteration: u64,
        _execution: crate::LnsDecisionExecutionContext,
        _phase: Option<u64>,
        _step_ordinal: u64,
        visit: &crate::PendingNeighborhoodOperatorVisit,
        code: crate::OperatorVisitWorkExhaustedCode,
    ) {
        let parent = OperatorVisitParent::Neighborhood {
            step: visit.step.clone(),
            occurrence: visit.occurrence.clone(),
            selection_record: Box::new(visit.selection_record.clone()),
            action: Box::new(visit.action.clone()),
            source_visit: visit.source_visit.clone(),
        };
        let id = OperatorVisitId {
            run_id: self.context.run_id.clone(),
            parent: parent.parent_id(),
            parent_visit_ordinal: 0,
        };
        self.append(LnsDecisionEvent::OperatorVisit(Box::new(
            OperatorVisitEvent {
                schema_version: OPERATOR_VISIT_EVENT_SCHEMA_VERSION,
                record_ordinal: DecisionRecordOrdinal(0),
                id,
                role: SearchOperatorRole::NeighborhoodRepair,
                parent,
                outcome: OperatorVisitOutcome::DeterministicWorkExhausted { code },
                domain_evidence: visit.domain_evidence.clone(),
                pre_lns_work: None,
                refinement_work: None,
            },
        )));
    }
}

fn transcript_has_selected(transcript: &OperatorSelectionTranscript) -> bool {
    transcript.attempts.iter().any(|attempt| {
        matches!(
            attempt.outcome,
            OperatorSelectionAttemptOutcomeDraft::Selected
        )
    })
}

fn transcript_all_ineligible(transcript: &OperatorSelectionTranscript) -> bool {
    transcript.attempts.is_empty()
        || transcript.attempts.iter().all(|attempt| {
            matches!(
                attempt.outcome,
                OperatorSelectionAttemptOutcomeDraft::Ineligible { .. }
            )
        })
}

fn nonselected_attempts(
    transcript: &OperatorSelectionTranscript,
) -> Vec<crate::OperatorSelectionAttemptRecord> {
    transcript
        .attempts
        .iter()
        .filter(|attempt| {
            !matches!(
                attempt.outcome,
                OperatorSelectionAttemptOutcomeDraft::Selected
            )
        })
        .cloned()
        .collect()
}

const fn visit_outcome(draft: OperatorSelectionAttemptOutcomeDraft) -> OperatorVisitOutcome {
    match draft {
        OperatorSelectionAttemptOutcomeDraft::Selected => {
            OperatorVisitOutcome::EligibleNoProposal {
                reason: crate::OperatorVisitNoProposalReason::EmptyBatch,
            }
        }
        OperatorSelectionAttemptOutcomeDraft::Ineligible { reason } => {
            OperatorVisitOutcome::Ineligible { reason }
        }
        OperatorSelectionAttemptOutcomeDraft::EligibleNoProposal { reason } => {
            OperatorVisitOutcome::EligibleNoProposal { reason }
        }
        OperatorSelectionAttemptOutcomeDraft::UnchangedNoOp => OperatorVisitOutcome::UnchangedNoOp,
        OperatorSelectionAttemptOutcomeDraft::Unsupported { code } => {
            OperatorVisitOutcome::Unsupported { code }
        }
        OperatorSelectionAttemptOutcomeDraft::DeterministicWorkExhausted { code } => {
            OperatorVisitOutcome::DeterministicWorkExhausted { code }
        }
        OperatorSelectionAttemptOutcomeDraft::Failed { code } => {
            OperatorVisitOutcome::Failed { code }
        }
    }
}
