// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Restoration and archive transitions for lifecycle validation.

use super::super::{
    LnsDecisionEvent, LnsDecisionStreamError, SearchStateAuthority, SearchableRestoreKind,
    SearchableRestoreOutcome, SearchableRestoreTransition, VisitContinuityViolation,
};
use super::state::{LifecycleValidationState, PendingFailedRestore};
use super::support::mint;

pub(super) fn validate_restore(
    record: &SearchableRestoreTransition,
    state: &mut LifecycleValidationState,
) -> Result<(), LnsDecisionStreamError> {
    use SearchableRestoreKind::{Archive, Compensation, ExplorationRoot, TrajectoryInstallation};

    if record.attempt_ordinal != state.restore_attempt {
        return Err(LnsDecisionStreamError::continuity(
            VisitContinuityViolation::RestoreAttemptOrdinalDiffers {
                observed: record.attempt_ordinal,
                expected: state.restore_attempt,
            },
        ));
    }
    let authority_matches = match record.kind {
        ExplorationRoot => record.authority == SearchStateAuthority::TrajectoryLocal,
        Archive | TrajectoryInstallation => record.authority == SearchStateAuthority::LiveCurrent,
        Compensation => true,
    };
    let outcome_matches = match record.outcome {
        SearchableRestoreOutcome::Restored => matches!(record.kind, Archive | ExplorationRoot),
        SearchableRestoreOutcome::Compensated => record.kind == Compensation,
        SearchableRestoreOutcome::Skipped => record.kind != TrajectoryInstallation,
        SearchableRestoreOutcome::Failed | SearchableRestoreOutcome::Mismatched => true,
    };
    let source_is_allowed = match record.kind {
        ExplorationRoot | Compensation => record.source_visit.is_none(),
        Archive | TrajectoryInstallation => true,
    };
    if !authority_matches || !outcome_matches || !source_is_allowed {
        return Err(LnsDecisionStreamError::InvalidRestoreAdvancement);
    }
    let disposition = record.outcome.disposition();
    let established = match (disposition, record.result_visit.as_ref()) {
        (crate::RestoreDisposition::Established, Some(result)) => Some(result),
        (crate::RestoreDisposition::Undisturbed | crate::RestoreDisposition::Disturbed, None) => {
            None
        }
        _ => return Err(LnsDecisionStreamError::InvalidRestoreAdvancement),
    };
    if record.kind == Archive {
        state.archive.restore(record)?;
    }
    let expected_before = state.searchable.for_authority(record.authority);
    if record.before_visit != *expected_before {
        return Err(LnsDecisionStreamError::continuity(
            VisitContinuityViolation::SourceVisitDiffers {
                observed: record.before_visit.clone(),
                expected: expected_before.clone(),
            },
        ));
    }
    if record.kind != SearchableRestoreKind::Compensation
        && let Some(failed) = state.last_failed_restore
    {
        return Err(LnsDecisionStreamError::continuity(
            VisitContinuityViolation::RestoreFollowsUncompensatedFailure {
                failed_attempt: failed.attempt,
                failed_kind: failed.kind,
                observed_attempt: record.attempt_ordinal,
                observed_kind: record.kind,
            },
        ));
    }
    if record.kind == SearchableRestoreKind::TrajectoryInstallation
        && record
            .source_visit
            .as_ref()
            .is_none_or(|source| !state.trajectory_visits.contains(source))
    {
        return Err(LnsDecisionStreamError::continuity(
            VisitContinuityViolation::TrajectoryNeverOpened {
                visit: record
                    .source_visit
                    .clone()
                    .unwrap_or_else(|| state.searchable.live().clone()),
            },
        ));
    }
    state.restore_attempt += 1;
    validate_compensation_join(record, state)?;
    if let Some(result) = established {
        mint(&mut state.last_minted, result)?;
        state
            .searchable
            .restore_established(record.authority, result.clone());
        return Ok(());
    }
    if disposition == crate::RestoreDisposition::Disturbed
        && record.kind != SearchableRestoreKind::Compensation
    {
        state.last_failed_restore = Some(PendingFailedRestore {
            attempt: record.attempt_ordinal,
            kind: record.kind,
            authority: record.authority,
            outcome: record.outcome,
        });
    }
    Ok(())
}

fn validate_compensation_join(
    record: &SearchableRestoreTransition,
    state: &mut LifecycleValidationState,
) -> Result<(), LnsDecisionStreamError> {
    use SearchableRestoreKind::Archive;

    match record.kind {
        SearchableRestoreKind::Compensation => {
            let Some(compensated) = record.compensates_attempt_ordinal else {
                return Err(LnsDecisionStreamError::InvalidRestoreAdvancement);
            };
            let Some(failed) = state.last_failed_restore.take() else {
                return Err(LnsDecisionStreamError::InvalidRestoreAdvancement);
            };
            if failed.attempt != compensated || failed.authority != record.authority {
                return Err(LnsDecisionStreamError::InvalidRestoreAdvancement);
            }
            if failed.kind == Archive {
                state.archive.compensation(failed.outcome, record.outcome)?;
            }
        }
        SearchableRestoreKind::ExplorationRoot
        | SearchableRestoreKind::Archive
        | SearchableRestoreKind::TrajectoryInstallation => {
            if record.compensates_attempt_ordinal.is_some() {
                return Err(LnsDecisionStreamError::InvalidRestoreAdvancement);
            }
        }
    }
    Ok(())
}

pub(super) fn validate_recovery_event(
    event: &LnsDecisionEvent,
    state: &LifecycleValidationState,
) -> Result<(), LnsDecisionStreamError> {
    if state
        .last_failed_restore
        .is_some_and(|pending| pending.kind == crate::SearchableRestoreKind::Archive)
        && !matches!(event, LnsDecisionEvent::SearchableRestoreTransition(transition) if transition.kind == crate::SearchableRestoreKind::Compensation)
    {
        return Err(LnsDecisionStreamError::InvalidRestoreAdvancement);
    }
    state.archive.check_next_event(event)
}

#[cfg(test)]
mod tests {
    use super::super::archive::validate_archive;
    use super::*;
    use crate::{
        DecisionRecordOrdinal, LnsArchiveDecisionEvent, LnsDecisionExecutionContext,
        LnsExplorationPhaseKind, SearchRunStartedTransition, SearchStateAuthority,
        SearchStateVisitId, SearchStateVisitIdentity, SearchableRestoreOutcome,
    };

    fn visit(ordinal: u64) -> SearchStateVisitIdentity {
        SearchStateVisitIdentity {
            run_id: "restore-authority-law".to_owned(),
            ordinal: SearchStateVisitId(ordinal),
        }
    }

    fn restore(
        state: &mut LifecycleValidationState,
        attempt: u64,
        authority: SearchStateAuthority,
        before: u64,
        result: u64,
    ) {
        if authority == SearchStateAuthority::LiveCurrent {
            let selection = selected_seed(state, attempt);
            validate_archive(&selection, state).expect("a selected seed has no proposal origin");
            let mut completion = selection;
            completion.action.kind = crate::LnsArchiveEventKind::RestoreCompleted;
            completion.action.selection_reason = None;
            completion.action.restore_outcome = Some(crate::LnsArchiveRestoreOutcome::Restored);
            validate_archive(&completion, state).expect("the selected seed restored");
        }
        validate_restore(
            &SearchableRestoreTransition {
                record_ordinal: DecisionRecordOrdinal(0),
                attempt_ordinal: attempt,
                kind: match authority {
                    SearchStateAuthority::LiveCurrent => SearchableRestoreKind::Archive,
                    SearchStateAuthority::TrajectoryLocal => SearchableRestoreKind::ExplorationRoot,
                },
                authority,
                before_visit: visit(before),
                source_visit: None,
                compensates_attempt_ordinal: None,
                outcome: SearchableRestoreOutcome::Restored,
                result_visit: Some(visit(result)),
            },
            state,
        )
        .expect("restore transition is valid");
    }

    fn selected_seed(state: &LifecycleValidationState, iteration: u64) -> LnsArchiveDecisionEvent {
        LnsArchiveDecisionEvent {
            record_ordinal: DecisionRecordOrdinal(0),
            origin_visit: None,
            entry_originating_proposal: None,
            causing_proposal: None,
            action: crate::LnsArchiveEvent {
                iteration,
                kind: crate::LnsArchiveEventKind::RestartSelected,
                fingerprint: Some(crate::StateFingerprint::from("seed")),
                source_accepted_iteration: Some(0),
                entry_originating_proposal: None,
                causing_proposal: None,
                score: Some(state.live_score.clone()),
                archive_size: 1,
                capacity: 16,
                retention: None,
                selection_reason: Some(crate::LnsArchiveSelectionReason {
                    policy: crate::LnsArchiveSelectionPolicy::BestScoreThenOldest,
                    restart_kind: Some(crate::LnsArchiveRestartKind::Intensification),
                    non_improving_iterations: 1,
                    label: "stagnation:1".to_owned(),
                    rng: None,
                }),
                restore_outcome: Some(crate::LnsArchiveRestoreOutcome::NotAttempted),
            },
        }
    }

    #[test]
    fn skipped_archive_restore_consumes_one_no_entry_selection() {
        let mut state = initial_state();
        let mut selection = selected_seed(&state, 0);
        selection.action.fingerprint = None;
        selection.action.source_accepted_iteration = None;
        selection.action.score = None;
        selection.action.archive_size = 0;
        let reason = selection
            .action
            .selection_reason
            .as_mut()
            .expect("selection reason");
        reason.restart_kind = None;
        selection.action.restore_outcome = Some(crate::LnsArchiveRestoreOutcome::NoEligibleEntry);

        let mut skipped = SearchableRestoreTransition {
            record_ordinal: DecisionRecordOrdinal(0),
            attempt_ordinal: 0,
            kind: SearchableRestoreKind::Archive,
            authority: SearchStateAuthority::LiveCurrent,
            before_visit: visit(0),
            source_visit: None,
            compensates_attempt_ordinal: None,
            outcome: SearchableRestoreOutcome::Skipped,
            result_visit: None,
        };
        assert_eq!(
            validate_restore(&skipped, &mut state),
            Err(LnsDecisionStreamError::InvalidArchiveProvenance),
            "a skipped archive restore needs recorded evidence that there was no eligible entry"
        );
        validate_archive(&selection, &mut state).expect("no eligible entry");
        validate_restore(&skipped, &mut state).expect("skip after no eligible entry");
        skipped.attempt_ordinal = 1;
        assert_eq!(
            validate_restore(&skipped, &mut state),
            Err(LnsDecisionStreamError::InvalidArchiveProvenance),
            "the second skip cannot reuse the first selection"
        );
    }

    #[test]
    fn a_no_entry_action_cannot_claim_a_selected_seed() {
        let mut state = initial_state();
        let mut selection = selected_seed(&state, 0);
        selection.action.restore_outcome = Some(crate::LnsArchiveRestoreOutcome::NoEligibleEntry);
        assert_eq!(
            validate_archive(&selection, &mut state),
            Err(LnsDecisionStreamError::InvalidArchiveProvenance)
        );
    }

    fn initial_state() -> LifecycleValidationState {
        let schema = crate::ScoreSchema::new("restore-authority-law", 1, ["value"])
            .expect("valid score schema");
        LifecycleValidationState::new(&SearchRunStartedTransition {
            record_ordinal: DecisionRecordOrdinal(0),
            visit: visit(0),
            initial_score: crate::EvaluatedScore {
                score: crate::MultiLevelScore::from_values(schema, [0]).expect("valid score"),
                status: crate::EvaluationStatus::ModelFeasible,
            },
            initial_fingerprint: None,
        })
    }

    #[test]
    fn rejects_restore_authority_and_outcome_that_cannot_be_produced() {
        for (kind, outcome) in [
            (
                SearchableRestoreKind::ExplorationRoot,
                SearchableRestoreOutcome::Restored,
            ),
            (
                SearchableRestoreKind::Archive,
                SearchableRestoreOutcome::Compensated,
            ),
        ] {
            let mut state = initial_state();
            let record = SearchableRestoreTransition {
                record_ordinal: DecisionRecordOrdinal(0),
                attempt_ordinal: 0,
                kind,
                authority: SearchStateAuthority::LiveCurrent,
                before_visit: visit(0),
                source_visit: None,
                compensates_attempt_ordinal: None,
                outcome,
                result_visit: Some(visit(1)),
            };
            assert_eq!(
                validate_restore(&record, &mut state),
                Err(LnsDecisionStreamError::InvalidRestoreAdvancement),
                "{kind:?} cannot establish a live visit with {outcome:?}"
            );
            assert_eq!(state.searchable.live(), &visit(0));
        }
    }

    #[test]
    fn restored_archive_requires_an_entry_to_have_been_selected() {
        let mut state = initial_state();
        let record = SearchableRestoreTransition {
            record_ordinal: DecisionRecordOrdinal(0),
            attempt_ordinal: 0,
            kind: SearchableRestoreKind::Archive,
            authority: SearchStateAuthority::LiveCurrent,
            before_visit: visit(0),
            source_visit: None,
            compensates_attempt_ordinal: None,
            outcome: SearchableRestoreOutcome::Restored,
            result_visit: Some(visit(1)),
        };
        assert_eq!(
            validate_restore(&record, &mut state),
            Err(LnsDecisionStreamError::InvalidArchiveProvenance)
        );
    }

    #[test]
    fn an_unsuccessful_installation_cannot_be_recorded_as_skipped() {
        let mut state = initial_state();
        restore(&mut state, 0, SearchStateAuthority::TrajectoryLocal, 0, 1);
        state.trajectory_visits.insert(visit(1));
        let record = SearchableRestoreTransition {
            record_ordinal: DecisionRecordOrdinal(0),
            attempt_ordinal: 1,
            kind: SearchableRestoreKind::TrajectoryInstallation,
            authority: SearchStateAuthority::LiveCurrent,
            before_visit: visit(0),
            source_visit: Some(visit(1)),
            compensates_attempt_ordinal: None,
            outcome: SearchableRestoreOutcome::Skipped,
            result_visit: None,
        };
        assert_eq!(
            validate_restore(&record, &mut state),
            Err(LnsDecisionStreamError::InvalidRestoreAdvancement)
        );
    }

    fn assert_exploration_uses_restored_live_state(depth: u64) {
        let mut state = initial_state();
        for attempt in 0..depth {
            restore(
                &mut state,
                attempt,
                SearchStateAuthority::TrajectoryLocal,
                attempt,
                attempt + 1,
            );
        }

        let restart = LnsDecisionExecutionContext::Exploration(LnsExplorationPhaseKind::Restart);
        assert_eq!(state.searchable.for_execution(restart), &visit(depth));
        restore(
            &mut state,
            depth,
            SearchStateAuthority::LiveCurrent,
            0,
            depth + 1,
        );
        assert_eq!(
            state.searchable.for_execution(restart),
            &visit(depth + 1),
            "a successful live restore abandons the speculative trajectory"
        );
    }

    #[test]
    fn a_live_restore_clears_the_previous_exploration_source() {
        assert_exploration_uses_restored_live_state(1);
    }

    proptest::proptest! {
        #[test]
        fn restored_live_source_supersedes_every_trajectory_depth(depth in 1_u64..16) {
            assert_exploration_uses_restored_live_state(depth);
        }
    }
}
