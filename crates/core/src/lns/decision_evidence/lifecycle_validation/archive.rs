// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Joins the selected archive entry, the restore attempt, and its completion.

use super::super::{
    LnsArchiveDecisionEvent, LnsDecisionEvent, LnsDecisionStreamError, SearchStateVisitIdentity,
    SearchableRestoreKind, SearchableRestoreOutcome, SearchableRestoreTransition,
};
use super::state::LifecycleValidationState;
use crate::{LnsArchiveEvent, LnsArchiveEventKind, LnsArchiveRestoreOutcome};

/// A selected seed may have no originating proposal or visit.
pub(super) struct SelectedArchiveEntry {
    origin_visit: Option<SearchStateVisitIdentity>,
    action: LnsArchiveEvent,
}

impl SelectedArchiveEntry {
    fn matches_completion(
        &self,
        completion: &LnsArchiveDecisionEvent,
        requested: SearchableRestoreOutcome,
    ) -> bool {
        use LnsArchiveRestoreOutcome::{
            RestoreRejected, RestoreUnsupported, Restored, RestoredFingerprintMismatch,
            RestoredModelInfeasible, RestoredScoreMismatch,
        };
        let actual = &completion.action;
        let selected = &self.action;
        actual.iteration == selected.iteration
            && actual.fingerprint == selected.fingerprint
            && actual.source_accepted_iteration == selected.source_accepted_iteration
            && actual.score == selected.score
            && actual.entry_originating_proposal == selected.entry_originating_proposal
            && completion.origin_visit == self.origin_visit
            && matches!(
                (requested, actual.restore_outcome),
                (SearchableRestoreOutcome::Restored, Some(Restored))
                    | (
                        SearchableRestoreOutcome::Failed,
                        Some(RestoreUnsupported | RestoreRejected)
                    )
                    | (
                        SearchableRestoreOutcome::Mismatched,
                        Some(
                            RestoredScoreMismatch
                                | RestoredFingerprintMismatch
                                | RestoredModelInfeasible
                        )
                    )
            )
    }
}

/// Successful completions precede the established visit. Failure completions
/// follow compensation, and only unverified recovery requires terminal closure.
#[derive(Default)]
pub(super) enum ArchiveReplay {
    #[default]
    Idle,
    AwaitingSkippedRestore,
    Selected(Box<SelectedArchiveEntry>),
    SuccessfulCompletion(Box<SelectedArchiveEntry>),
    AwaitingFailureCompletion {
        selected: Box<SelectedArchiveEntry>,
        requested: SearchableRestoreOutcome,
        requires_terminal: bool,
    },
    AwaitingResidueTerminal,
}

impl ArchiveReplay {
    pub(super) const fn requires_residue_terminal(&self) -> bool {
        matches!(self, Self::AwaitingResidueTerminal)
    }

    pub(super) fn check_next_event(
        &self,
        event: &LnsDecisionEvent,
    ) -> Result<(), LnsDecisionStreamError> {
        let matches = match self {
            Self::Idle => true,
            Self::AwaitingSkippedRestore => matches!(
                event,
                LnsDecisionEvent::SearchableRestoreTransition(transition)
                    if transition.kind == SearchableRestoreKind::Archive
                        && transition.outcome == SearchableRestoreOutcome::Skipped
            ),
            Self::Selected(_) => {
                matches!(
                    event,
                    LnsDecisionEvent::SearchableRestoreTransition(transition)
                        if matches!(transition.kind, SearchableRestoreKind::Archive | SearchableRestoreKind::Compensation)
                ) || matches!(
                    event, LnsDecisionEvent::ArchiveAction(action)
                        if action.action.kind == LnsArchiveEventKind::RestoreCompleted
                )
            }
            Self::SuccessfulCompletion(_) => matches!(
                event,
                LnsDecisionEvent::SearchableRestoreTransition(transition)
                    if transition.kind == SearchableRestoreKind::Archive
                        && transition.outcome == SearchableRestoreOutcome::Restored
            ),
            Self::AwaitingFailureCompletion { .. } => matches!(
                event, LnsDecisionEvent::ArchiveAction(action)
                    if action.action.kind == LnsArchiveEventKind::RestoreCompleted
            ),
            Self::AwaitingResidueTerminal => {
                matches!(event, LnsDecisionEvent::TerminalReturnedStateTransition(_))
            }
        };
        if matches {
            Ok(())
        } else {
            Err(LnsDecisionStreamError::InvalidRestoreAdvancement)
        }
    }

    pub(super) fn restore(
        &mut self,
        record: &SearchableRestoreTransition,
    ) -> Result<(), LnsDecisionStreamError> {
        match (&*self, record.outcome) {
            (Self::AwaitingSkippedRestore, SearchableRestoreOutcome::Skipped)
                if record.source_visit.is_none() =>
            {
                *self = Self::Idle;
                Ok(())
            }
            (Self::SuccessfulCompletion(selected), SearchableRestoreOutcome::Restored)
                if record.source_visit == selected.origin_visit =>
            {
                *self = Self::Idle;
                Ok(())
            }
            (
                Self::Selected(selected),
                SearchableRestoreOutcome::Failed | SearchableRestoreOutcome::Mismatched,
            ) if record.source_visit == selected.origin_visit => Ok(()),
            (Self::Selected(_), SearchableRestoreOutcome::Restored) => {
                Err(LnsDecisionStreamError::InvalidRestoreAdvancement)
            }
            _ => Err(LnsDecisionStreamError::InvalidArchiveProvenance),
        }
    }

    pub(super) fn compensation(
        &mut self,
        requested: SearchableRestoreOutcome,
        recovery: SearchableRestoreOutcome,
    ) -> Result<(), LnsDecisionStreamError> {
        let Self::Selected(selected) = std::mem::take(self) else {
            return Err(LnsDecisionStreamError::InvalidArchiveProvenance);
        };
        *self = Self::AwaitingFailureCompletion {
            selected,
            requested,
            requires_terminal: requested.leaves_unverified_state(recovery),
        };
        Ok(())
    }

    fn select(&mut self, record: &LnsArchiveDecisionEvent) -> Result<(), LnsDecisionStreamError> {
        if !matches!(self, Self::Idle) {
            return Err(LnsDecisionStreamError::InvalidRestoreAdvancement);
        }
        let action = &record.action;
        let restart_kind = action
            .selection_reason
            .as_ref()
            .map(|reason| reason.restart_kind);
        *self = match (
            action.restore_outcome,
            action.fingerprint.as_ref(),
            action.source_accepted_iteration,
            action.score.as_ref(),
            restart_kind,
        ) {
            (
                Some(LnsArchiveRestoreOutcome::NotAttempted),
                Some(_),
                Some(_),
                Some(_),
                Some(Some(_)),
            ) => Self::Selected(Box::new(SelectedArchiveEntry {
                origin_visit: record.origin_visit.clone(),
                action: action.clone(),
            })),
            (Some(LnsArchiveRestoreOutcome::NoEligibleEntry), None, None, None, Some(None))
                if record.origin_visit.is_none()
                    && record.entry_originating_proposal.is_none()
                    && action.entry_originating_proposal.is_none() =>
            {
                Self::AwaitingSkippedRestore
            }
            _ => return Err(LnsDecisionStreamError::InvalidArchiveProvenance),
        };
        Ok(())
    }

    fn complete(&mut self, record: &LnsArchiveDecisionEvent) -> Result<(), LnsDecisionStreamError> {
        let invalid = LnsDecisionStreamError::InvalidRestoreAdvancement;
        *self = match std::mem::take(self) {
            Self::Selected(selected) => {
                if !selected.matches_completion(record, SearchableRestoreOutcome::Restored) {
                    return Err(invalid);
                }
                Self::SuccessfulCompletion(selected)
            }
            Self::AwaitingFailureCompletion {
                selected,
                requested,
                requires_terminal,
            } => {
                if !selected.matches_completion(record, requested) {
                    return Err(invalid);
                }
                if requires_terminal {
                    Self::AwaitingResidueTerminal
                } else {
                    Self::Idle
                }
            }
            Self::Idle
            | Self::AwaitingSkippedRestore
            | Self::SuccessfulCompletion(_)
            | Self::AwaitingResidueTerminal => return Err(invalid),
        };
        Ok(())
    }
}

pub(super) fn validate_archive(
    record: &LnsArchiveDecisionEvent,
    state: &mut LifecycleValidationState,
) -> Result<(), LnsDecisionStreamError> {
    match record.entry_originating_proposal.as_ref() {
        Some(origin) if state.proposal_results.get(origin) != record.origin_visit.as_ref() => {
            return Err(LnsDecisionStreamError::InvalidArchiveProvenance);
        }
        None if record.origin_visit.is_some() => {
            return Err(LnsDecisionStreamError::InvalidArchiveProvenance);
        }
        Some(_) | None => {}
    }
    match record.action.kind {
        LnsArchiveEventKind::RestartSelected => state.archive.select(record)?,
        LnsArchiveEventKind::RestoreCompleted => state.archive.complete(record)?,
        LnsArchiveEventKind::Inserted
        | LnsArchiveEventKind::DuplicateMerged
        | LnsArchiveEventKind::Evicted
        | LnsArchiveEventKind::Disabled => {}
    }
    Ok(())
}
