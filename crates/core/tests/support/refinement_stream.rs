// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_core::{DecisionRecordOrdinal, LnsDecisionEvent, LnsDecisionStream};

#[expect(clippy::expect_used, reason = "fixture ordinals fail loudly")]
#[expect(
    clippy::redundant_pub_crate,
    reason = "shared integration-test support is included through private path modules"
)]
pub(crate) fn renumber(stream: &mut LnsDecisionStream) {
    for (index, event) in stream.events.iter_mut().enumerate() {
        let ordinal = DecisionRecordOrdinal(u64::try_from(index).expect("fixture ordinal"));
        match event {
            LnsDecisionEvent::Predecision(_) => {}
            LnsDecisionEvent::SearchRunStartedTransition(record) => record.record_ordinal = ordinal,
            LnsDecisionEvent::OperatorVisit(record) => record.record_ordinal = ordinal,
            LnsDecisionEvent::PreLnsSelectionTransition(record) => {
                record.record_ordinal = ordinal;
            }
            LnsDecisionEvent::ProposalRefinementLineage(record) => record.record_ordinal = ordinal,
            LnsDecisionEvent::TrialRollbackTransition(record) => record.record_ordinal = ordinal,
            LnsDecisionEvent::StepDecision(record) => record.record_ordinal = ordinal,
            LnsDecisionEvent::ProposalDecision(record) => record.record_ordinal = ordinal,
            LnsDecisionEvent::AppliedStateTransition(record) => record.record_ordinal = ordinal,
            LnsDecisionEvent::BestPromotion(record) => record.record_ordinal = ordinal,
            LnsDecisionEvent::TrajectoryCommit(record) => record.record_ordinal = ordinal,
            LnsDecisionEvent::TrajectoryInstallationTransition(record) => {
                record.record_ordinal = ordinal;
            }
            LnsDecisionEvent::ArchiveAction(record) => record.record_ordinal = ordinal,
            LnsDecisionEvent::SearchableRestoreTransition(record) => {
                record.record_ordinal = ordinal;
            }
            LnsDecisionEvent::TerminalReturnedStateTransition(record) => {
                record.record_ordinal = ordinal;
            }
        }
    }
}
