// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exhaustive canonical-event identity accessors shared by validators.

use super::{DecisionRecordOrdinal, LnsDecisionEvent, LnsDecisionStreamError};

#[expect(
    clippy::too_many_lines,
    reason = "closed event family is checked exhaustively"
)]
pub(super) fn ensure_event_run(
    event: &LnsDecisionEvent,
    run_id: &str,
) -> Result<(), LnsDecisionStreamError> {
    let mismatched = match event {
        LnsDecisionEvent::Predecision(record) => record.context().run_id != run_id,
        LnsDecisionEvent::SearchRunStartedTransition(record) => record.visit.run_id != run_id,
        LnsDecisionEvent::OperatorVisit(record) => record.id.run_id != run_id,
        LnsDecisionEvent::PreLnsSelectionTransition(record) => {
            let (source, producing) = match &record.selection {
                crate::PreLnsSelectionRecord::Selected {
                    source_visit,
                    origin,
                    ..
                } => (source_visit, &origin.producing_operator_visit),
                crate::PreLnsSelectionRecord::NoSelection {
                    source_visit,
                    producing_operator_visit,
                    ..
                } => (source_visit, producing_operator_visit),
            };
            source.run_id != run_id
                || producing.run_id != run_id
                || record
                    .resulting_visit
                    .as_ref()
                    .is_some_and(|visit| visit.run_id != run_id)
        }
        LnsDecisionEvent::ProposalRefinementLineage(record) => {
            record.root_producing_operator_visit.run_id != run_id
                || record
                    .retained
                    .iter()
                    .filter_map(|lineage| lineage.producing_operator_visit.as_ref())
                    .any(|visit| visit.run_id != run_id)
                || record
                    .unchanged_outputs
                    .iter()
                    .any(|output| output.producing_operator_visit.run_id != run_id)
                || record
                    .layer_transitions
                    .iter()
                    .filter_map(|transition| transition.rollback.as_ref())
                    .any(|boundary| boundary.triggering_operator_visit.run_id != run_id)
                || record
                    .rollback_boundaries
                    .iter()
                    .any(|boundary| boundary.triggering_operator_visit.run_id != run_id)
        }
        LnsDecisionEvent::TrialRollbackTransition(record) => {
            record.source_visit.run_id != run_id || proposal_run_mismatch(&record.proposal, run_id)
        }
        LnsDecisionEvent::StepDecision(record) => record.identity.run_id != run_id,
        LnsDecisionEvent::ProposalDecision(record) => {
            record.source_visit.run_id != run_id || proposal_run_mismatch(&record.identity, run_id)
        }
        LnsDecisionEvent::AppliedStateTransition(record) => {
            record.before_visit.run_id != run_id
                || record.result_visit.run_id != run_id
                || record.step.run_id != run_id
                || proposal_run_mismatch(&record.selected_proposal, run_id)
                || record
                    .accepted_proposals
                    .iter()
                    .any(|proposal| proposal_run_mismatch(proposal, run_id))
        }
        LnsDecisionEvent::BestPromotion(record) => {
            record.causing_visit.run_id != run_id
                || record.step.run_id != run_id
                || proposal_run_mismatch(&record.causing_proposal, run_id)
        }
        LnsDecisionEvent::TrajectoryCommit(record) => {
            record.trajectory_terminal_source_visit.run_id != run_id
                || record
                    .speculative_steps
                    .iter()
                    .any(|step| step.run_id != run_id)
        }
        LnsDecisionEvent::TrajectoryInstallationTransition(record) => {
            record.trajectory_terminal_source_visit.run_id != run_id
                || record.before_live_visit.run_id != run_id
                || record.result_visit.run_id != run_id
        }
        LnsDecisionEvent::ArchiveAction(record) => {
            record
                .origin_visit
                .as_ref()
                .is_some_and(|visit| visit.run_id != run_id)
                || record
                    .entry_originating_proposal
                    .as_ref()
                    .is_some_and(|proposal| proposal_run_mismatch(proposal, run_id))
                || record
                    .causing_proposal
                    .as_ref()
                    .is_some_and(|proposal| proposal_run_mismatch(proposal, run_id))
        }
        LnsDecisionEvent::SearchableRestoreTransition(record) => {
            record.before_visit.run_id != run_id
                || record
                    .source_visit
                    .as_ref()
                    .is_some_and(|visit| visit.run_id != run_id)
                || record
                    .result_visit
                    .as_ref()
                    .is_some_and(|visit| visit.run_id != run_id)
        }
        LnsDecisionEvent::TerminalReturnedStateTransition(record) => {
            record.last_searchable_visit.run_id != run_id
        }
    };
    if mismatched {
        Err(LnsDecisionStreamError::ContextIdentityMismatch)
    } else {
        Ok(())
    }
}

fn proposal_run_mismatch(proposal: &super::LnsProposalDecisionIdentity, run_id: &str) -> bool {
    proposal.step.run_id != run_id
        || proposal
            .producing_operator_visit
            .as_ref()
            .is_some_and(|visit| visit.run_id != run_id)
}

pub(super) const fn record_ordinal(event: &LnsDecisionEvent) -> DecisionRecordOrdinal {
    match event {
        LnsDecisionEvent::Predecision(record) => record.record_ordinal(),
        LnsDecisionEvent::SearchRunStartedTransition(record) => record.record_ordinal,
        LnsDecisionEvent::OperatorVisit(record) => record.record_ordinal,
        LnsDecisionEvent::PreLnsSelectionTransition(record) => record.record_ordinal,
        LnsDecisionEvent::ProposalRefinementLineage(record) => record.record_ordinal,
        LnsDecisionEvent::TrialRollbackTransition(record) => record.record_ordinal,
        LnsDecisionEvent::StepDecision(record) => record.record_ordinal,
        LnsDecisionEvent::ProposalDecision(record) => record.record_ordinal,
        LnsDecisionEvent::AppliedStateTransition(record) => record.record_ordinal,
        LnsDecisionEvent::BestPromotion(record) => record.record_ordinal,
        LnsDecisionEvent::TrajectoryCommit(record) => record.record_ordinal,
        LnsDecisionEvent::TrajectoryInstallationTransition(record) => record.record_ordinal,
        LnsDecisionEvent::ArchiveAction(record) => record.record_ordinal,
        LnsDecisionEvent::SearchableRestoreTransition(record) => record.record_ordinal,
        LnsDecisionEvent::TerminalReturnedStateTransition(record) => record.record_ordinal,
    }
}
