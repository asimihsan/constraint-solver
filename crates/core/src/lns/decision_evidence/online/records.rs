// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Non-iteration online decision records.

use super::{
    DecisionRecordOrdinal, LnsDecisionEvent, LnsProposalDecisionIdentity, LnsStepDecisionEvent,
    LnsStepDecisionOutcome, OnlineDecisionRecorder, step_identity,
};

impl OnlineDecisionRecorder {
    #[expect(
        clippy::too_many_arguments,
        reason = "the exact preproposal identity remains explicit"
    )]
    pub(super) fn append_preproposal(
        &mut self,
        outer_iteration: u64,
        execution: crate::LnsDecisionExecutionContext,
        phase_instance_ordinal: Option<u64>,
        trajectory_ordinal: Option<u64>,
        step_decision_ordinal: u64,
        outcome: LnsStepDecisionOutcome,
    ) {
        self.append(LnsDecisionEvent::StepDecision(Box::new(
            LnsStepDecisionEvent {
                record_ordinal: DecisionRecordOrdinal(0),
                identity: step_identity(
                    &self.context,
                    outer_iteration,
                    execution,
                    phase_instance_ordinal,
                    trajectory_ordinal,
                    step_decision_ordinal,
                ),
                neighborhood: None,
                outcome,
            },
        )));
    }

    pub(super) fn append_archive(&mut self, event: &crate::LnsArchiveEvent) {
        let entry_originating_proposal = event.entry_originating_proposal.as_ref().map(|origin| {
            LnsProposalDecisionIdentity::from_origin(self.context.run_id.clone(), origin)
        });
        let causing_proposal = event.causing_proposal.as_ref().map(|origin| {
            LnsProposalDecisionIdentity::from_origin(self.context.run_id.clone(), origin)
        });
        let origin_visit = event
            .entry_originating_proposal
            .as_ref()
            .and_then(|origin| self.origin_visits.get(origin))
            .cloned();
        if event.kind == crate::LnsArchiveEventKind::RestartSelected {
            self.selected_archive_origin_visit.clone_from(&origin_visit);
        }
        self.append(LnsDecisionEvent::ArchiveAction(Box::new(
            crate::LnsArchiveDecisionEvent {
                record_ordinal: DecisionRecordOrdinal(0),
                origin_visit,
                action: event.clone(),
                entry_originating_proposal,
                causing_proposal,
            },
        )));
    }

    pub(super) const fn retain_terminal_restore(
        &mut self,
        outcome: crate::LnsLifecycleRestoreOutcome,
        compensation: bool,
    ) {
        if compensation {
            self.terminal_compensation = Some(outcome);
        } else {
            self.terminal_requested_restore = Some(outcome);
        }
    }
}
