// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Archive-restart lifecycle projection.

use crate::{
    EvaluatedScore, LnsArchiveEvent, LnsLifecycleEvent, LnsLifecycleIdentity, LnsLifecycleObserver,
    LnsLifecycleRestoreOutcome, LnsLifecycleRestoreSource, LnsRestoreScore, LnsStateRestoreError,
    StateFingerprint,
    lns::orchestrator::LnsProblem,
    lns::score_state::{LnsScoreRole, LnsScoreStateError, validate_lns_score},
};

pub(super) fn observe_archive_events(
    observer: &mut dyn LnsLifecycleObserver,
    events: &[LnsArchiveEvent],
) {
    for event in events {
        observer.on_archive_decision(event);
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "each archive restore record needs exact source, state, and outcome attribution"
)]
pub(super) fn observe_restore<P: LnsProblem>(
    observer: &mut dyn LnsLifecycleObserver,
    problem: &P,
    iteration: u64,
    pre_fingerprint: Option<StateFingerprint>,
    pre_score: impl Into<LnsRestoreScore>,
    source: LnsLifecycleRestoreSource,
    outcome: LnsLifecycleRestoreOutcome,
    post_score: impl Into<LnsRestoreScore>,
) {
    if !observer.wants_lifecycle_events() {
        return;
    }
    observer.on_lifecycle_event(&LnsLifecycleEvent::SearchableArchiveRestore {
        source,
        identity: LnsLifecycleIdentity {
            exploration_restore: None,
            iteration: Some(iteration),
            neighborhood: None,
            operator_id: None,
            candidate_id: None,
            assignment_fingerprint: None,
            pre_fingerprint,
            post_fingerprint: problem.state_fingerprint(),
            pre_score: pre_score.into(),
            post_score: post_score.into(),
        },
        outcome,
    });
}

#[expect(
    clippy::too_many_arguments,
    reason = "the compensation record must retain both the requested transition and its recovery state"
)]
pub(super) fn compensate_latest<P: LnsProblem>(
    observer: &mut dyn LnsLifecycleObserver,
    problem: &mut P,
    iteration: u64,
    pre_fingerprint: Option<StateFingerprint>,
    pre_score: EvaluatedScore,
    requested_post_score: EvaluatedScore,
    source: LnsLifecycleRestoreSource,
    latest_snapshot: Option<P::StateSnapshot>,
    current_score: &mut EvaluatedScore,
    requested_outcome: LnsLifecycleRestoreOutcome,
    requested_visit: Option<&crate::SearchStateVisitIdentity>,
) -> Result<Option<EvaluatedScore>, LnsScoreStateError> {
    let expected_schema = pre_score.score.schema().identity().clone();
    observer.complete_searchable_restore(requested_visit, requested_outcome);
    observe_restore(
        observer,
        problem,
        iteration,
        pre_fingerprint.clone(),
        pre_score.clone(),
        source.clone(),
        requested_outcome,
        requested_post_score.clone(),
    );
    let compensation_pre_fingerprint = problem.state_fingerprint();
    let compensation_visit = observer.reserve_searchable_restore(
        crate::SearchableRestoreKind::Compensation,
        crate::SearchStateAuthority::LiveCurrent,
    );
    let compensation_outcome = restore_latest(
        problem,
        latest_snapshot,
        &pre_score,
        pre_fingerprint.as_ref(),
        current_score,
    );
    observer.complete_searchable_restore(compensation_visit.as_ref(), compensation_outcome);
    observe_restore(
        observer,
        problem,
        iteration,
        compensation_pre_fingerprint,
        requested_post_score,
        source,
        compensation_outcome,
        current_score.clone(),
    );
    validate_lns_score(current_score, LnsScoreRole::Current, Some(&expected_schema))?;
    Ok(crate::SearchableRestoreOutcome::from(requested_outcome)
        .leaves_unverified_state(compensation_outcome.into())
        .then_some(pre_score))
}

fn restore_latest<P: LnsProblem>(
    problem: &mut P,
    latest_snapshot: Option<P::StateSnapshot>,
    expected_score: &EvaluatedScore,
    expected_fingerprint: Option<&StateFingerprint>,
    current_score: &mut EvaluatedScore,
) -> LnsLifecycleRestoreOutcome {
    let Some(snapshot) = latest_snapshot else {
        *current_score = problem.current_score();
        return LnsLifecycleRestoreOutcome::NotAttempted;
    };
    let restored = problem.restore_state(snapshot);
    // Even a rejected compensation can leave the failed requested state live.
    *current_score = problem.current_score();
    match restored {
        Ok(()) if *current_score != *expected_score => LnsLifecycleRestoreOutcome::ScoreMismatch,
        Ok(())
            if expected_fingerprint.is_some()
                && problem.state_fingerprint().as_ref() != expected_fingerprint =>
        {
            LnsLifecycleRestoreOutcome::FingerprintMismatch
        }
        Ok(()) => LnsLifecycleRestoreOutcome::CompensatedLatestAccepted,
        Err(LnsStateRestoreError::Unsupported) => LnsLifecycleRestoreOutcome::Unsupported,
        Err(LnsStateRestoreError::Rejected) => LnsLifecycleRestoreOutcome::Rejected,
    }
}
