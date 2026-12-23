// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Terminal closure checks for lifecycle validation.

use super::super::{
    LnsDecisionStreamError, SearchRunStartedTransition, TerminalReturnedStateSource,
    TerminalReturnedStateTransition, VisitContinuityViolation,
};
use super::state::LifecycleValidationState;
use super::support::valid_terminal_source;

pub(super) fn validate_terminal(
    record: &TerminalReturnedStateTransition,
    terminal: &TerminalReturnedStateTransition,
    start: &SearchRunStartedTransition,
    state: &LifecycleValidationState,
) -> Result<(), LnsDecisionStreamError> {
    let valid_source = if state.archive.requires_residue_terminal() {
        record.source == TerminalReturnedStateSource::FailedRestoreResidue
            && record.requested_restore_outcome.is_none()
            && record.compensation_outcome.is_none()
    } else {
        valid_terminal_source(
            record,
            start,
            &state.live_score,
            state.live_fingerprint.as_ref(),
            state.live_selection,
        )
    };
    if record.last_searchable_visit != *state.searchable.live()
        || record.record_ordinal != terminal.record_ordinal
        || !valid_source
    {
        return Err(LnsDecisionStreamError::InvalidTerminalClosure);
    }
    Ok(())
}

pub(super) fn validate_final_closure(
    state: &LifecycleValidationState,
    stream: &super::super::LnsDecisionStream,
) -> Result<(), LnsDecisionStreamError> {
    if !state.rollbacks.is_empty() || state.pending_rollback.is_some() {
        return Err(LnsDecisionStreamError::InvalidTrialRollback);
    }
    if state.pending_pre_lns_visit.is_some() {
        return Err(LnsDecisionStreamError::MissingPreLnsSelectionTransition);
    }
    if !state.refinement_lineage.is_empty() {
        return Err(LnsDecisionStreamError::InvalidRefinementLineage);
    }
    if state
        .realized_operator_visits
        .values()
        .any(|visit| visit.expected_count() != visit.observed_count())
    {
        return Err(LnsDecisionStreamError::MismatchedOperatorVisitProposalCount);
    }
    if let Some(unapplied) = state
        .proposal_sources
        .keys()
        .filter(|proposal| {
            stream
                .proposal_decisions()
                .any(|record| record.identity == **proposal && record.disposition.selected())
        })
        .find(|proposal| !state.applied.contains(*proposal))
    {
        return Err(LnsDecisionStreamError::continuity(
            VisitContinuityViolation::SelectedProposalNeverApplied {
                proposal: Box::new(unapplied.clone()),
            },
        ));
    }
    Ok(())
}
