// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Single append authority for run-qualified decision and lifecycle records.

use super::{DecisionRecordOrdinal, LnsDecisionEvent};

pub(super) fn set_record_ordinal(event: &mut LnsDecisionEvent, ordinal: DecisionRecordOrdinal) {
    match event {
        LnsDecisionEvent::Predecision(record) => record.set_record_ordinal(ordinal),
        LnsDecisionEvent::SearchRunStartedTransition(record) => record.record_ordinal = ordinal,
        LnsDecisionEvent::OperatorVisit(record) => record.record_ordinal = ordinal,
        LnsDecisionEvent::PreLnsSelectionTransition(record) => record.record_ordinal = ordinal,
        LnsDecisionEvent::ProposalRefinementLineage(record) => record.record_ordinal = ordinal,
        LnsDecisionEvent::TrialRollbackTransition(record) => record.record_ordinal = ordinal,
        LnsDecisionEvent::StepDecision(record) => record.record_ordinal = ordinal,
        LnsDecisionEvent::ProposalDecision(record) => record.record_ordinal = ordinal,
        LnsDecisionEvent::AppliedStateTransition(record) => record.record_ordinal = ordinal,
        LnsDecisionEvent::TrajectoryInstallationTransition(record) => {
            record.record_ordinal = ordinal;
        }
        LnsDecisionEvent::BestPromotion(record) => record.record_ordinal = ordinal,
        LnsDecisionEvent::TrajectoryCommit(record) => record.record_ordinal = ordinal,
        LnsDecisionEvent::ArchiveAction(record) => record.record_ordinal = ordinal,
        LnsDecisionEvent::SearchableRestoreTransition(record) => record.record_ordinal = ordinal,
        LnsDecisionEvent::TerminalReturnedStateTransition(record) => {
            record.record_ordinal = ordinal;
        }
    }
}
