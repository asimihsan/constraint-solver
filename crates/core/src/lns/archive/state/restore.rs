// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Atomic archive restart and objective-pair verification.

use crate::{
    EvaluatedScore, LnsLifecycleObserver, LnsLifecycleRestoreOutcome, LnsRestoreScore,
    LnsStateRestoreError,
    lns::{
        ArchiveObjectiveRestoreError, LnsRunError, ObjectiveRestoreCaptureError,
        objective_evidence::{ObjectiveRuntimeAuthority, restore_failure_outcome},
        orchestrator::LnsProblem,
        score_state::{LnsScoreRole, LnsScoreStateError, validate_lns_score},
    },
};

use super::super::{
    events::{restart_event_without_entry, restart_selected_event, restore_completed_event},
    report::{LnsArchiveEvent, LnsArchiveRestoreOutcome},
};
use super::{ArchiveIteration, LnsArchiveState, lifecycle, restart};

impl<StateSnapshot: Clone> LnsArchiveState<StateSnapshot> {
    pub(super) fn restart_from_archive<P>(
        &mut self,
        problem: &mut P,
        iteration: u64,
        current_score: &mut EvaluatedScore,
        observer: &mut dyn LnsLifecycleObserver,
        objective_authority: &mut ObjectiveRuntimeAuthority<'_, P>,
    ) -> Result<ArchiveIteration, LnsRunError>
    where
        P: LnsProblem<StateSnapshot = StateSnapshot>,
    {
        let Some(index) = self.select_index() else {
            return Ok(ArchiveIteration {
                events: self.record_no_entry(iteration, observer),
                ..ArchiveIteration::default()
            });
        };
        if objective_authority.is_enabled() {
            self.restart_enabled(
                problem,
                iteration,
                index,
                current_score,
                observer,
                objective_authority,
            )
        } else {
            self.restart_disabled(problem, iteration, index, current_score, observer)
        }
    }

    fn record_no_entry(
        &self,
        iteration: u64,
        observer: &mut dyn LnsLifecycleObserver,
    ) -> Vec<LnsArchiveEvent> {
        let event = restart_event_without_entry(
            iteration,
            self.entries.len(),
            self.options.capacity,
            self.selection_reason(None),
        );
        observer.on_archive_decision(&event);
        let reserved = observer.reserve_searchable_restore(
            crate::SearchableRestoreKind::Archive,
            crate::SearchStateAuthority::LiveCurrent,
        );
        observer.complete_searchable_restore(
            reserved.as_ref(),
            LnsLifecycleRestoreOutcome::NoEligibleEntry,
        );
        vec![event]
    }

    fn restart_disabled<P>(
        &mut self,
        problem: &mut P,
        iteration: u64,
        index: usize,
        current_score: &mut EvaluatedScore,
        observer: &mut dyn LnsLifecycleObserver,
    ) -> Result<ArchiveIteration, LnsRunError>
    where
        P: LnsProblem<StateSnapshot = StateSnapshot>,
    {
        let selected_report = self.entries[index].report.clone();
        let source = self.restore_source(index);
        let mut events = self.selected_events(iteration, index, observer);
        let pre_score = problem.current_score();
        let pre_fingerprint = problem.state_fingerprint();
        let latest_snapshot = problem.snapshot_state();
        let reserved = observer.reserve_searchable_restore(
            crate::SearchableRestoreKind::Archive,
            crate::SearchStateAuthority::LiveCurrent,
        );
        let requested = problem.restore_state(self.entries[index].snapshot.clone());
        let observed = if requested.is_ok() {
            problem.current_score()
        } else {
            pre_score.clone()
        };
        let validation = validate_lns_score(
            &observed,
            LnsScoreRole::Restored,
            Some(selected_report.score.score.schema().identity()),
        );
        let (lifecycle_outcome, outcome) = match requested {
            Err(error) => domain_failure_outcomes(error),
            Ok(()) if matches!(&validation, Err(LnsScoreStateError::InvalidStatus { .. })) => (
                LnsLifecycleRestoreOutcome::ScoreMismatch,
                LnsArchiveRestoreOutcome::RestoredModelInfeasible,
            ),
            Ok(()) if validation.is_err() || observed != selected_report.score => (
                LnsLifecycleRestoreOutcome::ScoreMismatch,
                LnsArchiveRestoreOutcome::RestoredScoreMismatch,
            ),
            Ok(())
                if problem.state_fingerprint().as_ref() != Some(&selected_report.fingerprint) =>
            {
                (
                    LnsLifecycleRestoreOutcome::FingerprintMismatch,
                    LnsArchiveRestoreOutcome::RestoredFingerprintMismatch,
                )
            }
            Ok(()) => (
                LnsLifecycleRestoreOutcome::Restored,
                LnsArchiveRestoreOutcome::Restored,
            ),
        };
        let compensation = if outcome == LnsArchiveRestoreOutcome::Restored {
            *current_score = observed;
            Ok(None)
        } else {
            lifecycle::compensate_latest(
                observer,
                problem,
                iteration,
                pre_fingerprint.clone(),
                pre_score.clone(),
                observed,
                source.clone(),
                latest_snapshot,
                current_score,
                lifecycle_outcome,
                reserved.as_ref(),
            )
        };
        self.finish_restart(
            problem,
            iteration,
            index,
            observer,
            reserved.as_ref(),
            pre_fingerprint,
            pre_score,
            source,
            outcome,
            &mut events,
        );
        validation?;
        Ok(ArchiveIteration {
            events,
            prior_accepted_before_residue: compensation?,
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "enabled restore and compensation are one fail-closed atomic transition"
    )]
    fn restart_enabled<P>(
        &mut self,
        problem: &mut P,
        iteration: u64,
        index: usize,
        current_score: &mut EvaluatedScore,
        observer: &mut dyn LnsLifecycleObserver,
        authority: &mut ObjectiveRuntimeAuthority<'_, P>,
    ) -> Result<ArchiveIteration, LnsRunError>
    where
        P: LnsProblem<StateSnapshot = StateSnapshot>,
    {
        let expected_fingerprint = self.entries[index].report.fingerprint.clone();
        let expected = self.entries[index]
            .objective_state
            .clone()
            .ok_or_else(missing_pair_error)?;
        let prior_current = authority.current_pair().ok_or_else(missing_pair_error)?;
        let prior_best = authority.best_pair().ok_or_else(missing_pair_error)?;
        let source = self.restore_source(index);
        let mut events = self.selected_events(iteration, index, observer);
        let pre_fingerprint = problem.state_fingerprint();
        let latest_snapshot = problem.snapshot_state();
        let reserved = observer.reserve_searchable_restore(
            crate::SearchableRestoreKind::Archive,
            crate::SearchStateAuthority::LiveCurrent,
        );
        let pre_score = LnsRestoreScore::Observed(prior_current.score.clone());
        let requested = authority.restore_observed(
            problem,
            Some(self.entries[index].snapshot.clone()),
            &pre_score,
            &expected,
            Some(&expected_fingerprint),
        );
        if let Err(primary) = requested.verification {
            let requested_outcome = restore_failure_outcome(&primary);
            observer.complete_searchable_restore(reserved.as_ref(), requested_outcome);
            lifecycle::observe_restore(
                observer,
                problem,
                iteration,
                pre_fingerprint.clone(),
                pre_score,
                source.clone(),
                requested_outcome,
                requested.score.clone(),
            );
            let compensation_pre_fingerprint = observer
                .wants_lifecycle_events()
                .then(|| problem.state_fingerprint())
                .flatten();
            let compensation_visit = observer.reserve_searchable_restore(
                crate::SearchableRestoreKind::Compensation,
                crate::SearchStateAuthority::LiveCurrent,
            );
            let compensation = authority.restore_observed(
                problem,
                latest_snapshot,
                &requested.score,
                &prior_current,
                pre_fingerprint.as_ref(),
            );
            let compensation_outcome = match compensation.verification.as_ref() {
                Ok(()) => {
                    *current_score = prior_current.score.clone();
                    authority.install_pairs(Some(prior_current), Some(prior_best));
                    LnsLifecycleRestoreOutcome::CompensatedLatestAccepted
                }
                Err(error) => restore_failure_outcome(error),
            };
            observer.complete_searchable_restore(compensation_visit.as_ref(), compensation_outcome);
            lifecycle::observe_restore(
                observer,
                problem,
                iteration,
                compensation_pre_fingerprint,
                requested.score,
                source,
                compensation_outcome,
                compensation.score,
            );
            return Err(ArchiveObjectiveRestoreError {
                primary,
                compensation: compensation.verification.err(),
            }
            .into());
        }
        authority.install_pairs(Some(expected.clone()), Some(prior_best));
        *current_score = expected.score;
        self.finish_restart(
            problem,
            iteration,
            index,
            observer,
            reserved.as_ref(),
            pre_fingerprint,
            prior_current.score,
            source,
            LnsArchiveRestoreOutcome::Restored,
            &mut events,
        );
        Ok(ArchiveIteration {
            events,
            ..ArchiveIteration::default()
        })
    }

    fn selected_events(
        &self,
        iteration: u64,
        index: usize,
        observer: &mut dyn LnsLifecycleObserver,
    ) -> Vec<LnsArchiveEvent> {
        let event = restart_selected_event(
            iteration,
            &self.entries[index].report,
            self.entries.len(),
            self.options.capacity,
            self.selection_reason(Some(index)),
        );
        observer.on_archive_decision(&event);
        vec![event]
    }

    fn restore_source(&self, index: usize) -> crate::LnsLifecycleRestoreSource {
        let report = &self.entries[index].report;
        crate::LnsLifecycleRestoreSource::Archive {
            fingerprint: report.fingerprint.clone(),
            accepted_iteration: report.accepted_iteration,
            restart_kind: restart::kind(&self.entries, index),
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "archive completion retains exact lifecycle transition attribution"
    )]
    fn finish_restart<P: LnsProblem>(
        &mut self,
        problem: &P,
        iteration: u64,
        index: usize,
        observer: &mut dyn LnsLifecycleObserver,
        reserved: Option<&crate::SearchStateVisitIdentity>,
        pre_fingerprint: Option<crate::StateFingerprint>,
        pre_score: EvaluatedScore,
        source: crate::LnsLifecycleRestoreSource,
        outcome: LnsArchiveRestoreOutcome,
        events: &mut Vec<LnsArchiveEvent>,
    ) {
        let completed = restore_completed_event(
            iteration,
            &self.entries[index].report,
            self.entries.len(),
            self.options.capacity,
            outcome,
        );
        observer.on_archive_decision(&completed);
        events.push(completed);
        if outcome == LnsArchiveRestoreOutcome::Restored {
            self.entries[index].report.last_selected_iteration = Some(iteration);
            self.non_improving_iterations = 0;
            observer.complete_searchable_restore(reserved, LnsLifecycleRestoreOutcome::Restored);
            lifecycle::observe_restore(
                observer,
                problem,
                iteration,
                pre_fingerprint,
                pre_score,
                source,
                LnsLifecycleRestoreOutcome::Restored,
                self.entries[index].report.score.clone(),
            );
        }
    }
}

fn missing_pair_error() -> LnsRunError {
    ArchiveObjectiveRestoreError {
        primary: ObjectiveRestoreCaptureError::MissingStoredPair,
        compensation: None,
    }
    .into()
}

const fn domain_failure_outcomes(
    error: LnsStateRestoreError,
) -> (LnsLifecycleRestoreOutcome, LnsArchiveRestoreOutcome) {
    match error {
        LnsStateRestoreError::Unsupported => (
            LnsLifecycleRestoreOutcome::Unsupported,
            LnsArchiveRestoreOutcome::RestoreUnsupported,
        ),
        LnsStateRestoreError::Rejected => (
            LnsLifecycleRestoreOutcome::Rejected,
            LnsArchiveRestoreOutcome::RestoreRejected,
        ),
    }
}
