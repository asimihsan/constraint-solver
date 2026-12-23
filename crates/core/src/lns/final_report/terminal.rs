// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Terminal best-state objective authority.

use crate::{
    EvaluatedScore, LnsLifecycleEvent, LnsLifecycleIdentity, LnsLifecycleObserver,
    LnsLifecycleRestoreOutcome, LnsRestoreScore,
};

use crate::lns::{
    LnsFinalStateOutcome, LnsFinalStatePolicy, LnsFinalStateReport, LnsRunError,
    ObjectiveRestoreCaptureError, TerminalObjectiveRestoreError,
    objective_evidence::{
        ObjectiveRuntimeAuthority, StoredObjectiveState, restore_failure_outcome,
    },
    orchestrator::LnsProblem,
};

use super::{
    BestStateSnapshot, FinalStateResolution, IdentifiedSnapshot, final_state_resolution_disabled,
};

#[expect(
    clippy::too_many_arguments,
    reason = "terminal resolution keeps policy, score, snapshot, observer, and objective authority explicit"
)]
pub(super) fn final_state_resolution<P: LnsProblem>(
    problem: &mut P,
    policy: LnsFinalStatePolicy,
    latest_accepted_score: &EvaluatedScore,
    best_score: &EvaluatedScore,
    best_state: BestStateSnapshot<P::StateSnapshot>,
    observer: &mut dyn LnsLifecycleObserver,
    authority: &mut ObjectiveRuntimeAuthority<'_, P>,
) -> Result<FinalStateResolution, LnsRunError> {
    if !authority.is_enabled() {
        return final_state_resolution_disabled(
            problem,
            policy,
            latest_accepted_score,
            best_score,
            best_state,
            observer,
        )
        .map_err(Into::into);
    }
    if policy == LnsFinalStatePolicy::LastAccepted || latest_accepted_score == best_score {
        return Ok(latest_accepted(
            policy,
            best_state.status,
            latest_accepted_score,
        ));
    }
    let Some(snapshot) = best_state.snapshot else {
        return Ok(FinalStateResolution {
            report: LnsFinalStateReport {
                policy,
                snapshot_status: best_state.status,
                outcome: LnsFinalStateOutcome::SnapshotUnavailable,
            },
            returned_score: latest_accepted_score.clone(),
        });
    };
    restore_best_enabled(
        problem,
        policy,
        best_score,
        best_state.status,
        snapshot,
        best_state.objective_state,
        observer,
        authority,
    )
}

fn latest_accepted(
    policy: LnsFinalStatePolicy,
    status: crate::LnsStateSnapshotStatus,
    score: &EvaluatedScore,
) -> FinalStateResolution {
    FinalStateResolution {
        report: LnsFinalStateReport {
            policy,
            snapshot_status: status,
            outcome: LnsFinalStateOutcome::LatestAccepted,
        },
        returned_score: score.clone(),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "terminal restore keeps domain and objective authorities explicit"
)]
fn restore_best_enabled<P: LnsProblem>(
    problem: &mut P,
    policy: LnsFinalStatePolicy,
    best_score: &EvaluatedScore,
    snapshot_status: crate::LnsStateSnapshotStatus,
    best_snapshot: IdentifiedSnapshot<P::StateSnapshot>,
    expected_best: Option<StoredObjectiveState>,
    observer: &mut dyn LnsLifecycleObserver,
    authority: &mut ObjectiveRuntimeAuthority<'_, P>,
) -> Result<FinalStateResolution, LnsRunError> {
    let expected_pair = expected_best.ok_or_else(missing_pair_error)?;
    if expected_pair.score != *best_score {
        return Err(missing_pair_error());
    }
    let prior_current = authority
        .current_pair()
        .ok_or(LnsRunError::ObjectiveRuntimePairMissing)?;
    let prior_best = authority
        .best_pair()
        .ok_or(LnsRunError::ObjectiveRuntimePairMissing)?;
    let (latest_snapshot, pre_fingerprint) = IdentifiedSnapshot::capture_before_restore(problem);
    let source = crate::LnsLifecycleRestoreSource::TerminalBestKnown {
        policy,
        target_score: best_score.clone(),
    };
    let pre_score = LnsRestoreScore::Observed(prior_current.score.clone());
    let requested = authority.restore_observed(
        problem,
        Some(best_snapshot.state),
        &pre_score,
        &expected_pair,
        best_snapshot.fingerprint.as_ref(),
    );
    if let Err(primary) = requested.verification {
        observe_terminal_restore(
            observer,
            problem,
            pre_fingerprint,
            pre_score,
            source.clone(),
            restore_failure_outcome(&primary),
            false,
            requested.score.clone(),
        );
        let compensation_pre_fingerprint = lifecycle_fingerprint(observer, problem);
        let (snapshot, expected_fingerprint) = latest_snapshot.map_or((None, None), |snapshot| {
            (Some(snapshot.state), snapshot.fingerprint)
        });
        let compensation = authority.restore_observed(
            problem,
            snapshot,
            &requested.score,
            &prior_current,
            expected_fingerprint.as_ref(),
        );
        let compensation_outcome = match compensation.verification.as_ref() {
            Ok(()) => {
                authority.install_pairs(Some(prior_current), Some(prior_best));
                LnsLifecycleRestoreOutcome::CompensatedLatestAccepted
            }
            Err(error) => restore_failure_outcome(error),
        };
        observe_terminal_restore(
            observer,
            problem,
            compensation_pre_fingerprint,
            requested.score,
            source,
            compensation_outcome,
            true,
            compensation.score,
        );
        return Err(TerminalObjectiveRestoreError {
            primary,
            compensation: compensation.verification.err(),
        }
        .into());
    }
    authority.install_pairs(Some(expected_pair.clone()), Some(expected_pair.clone()));
    observe_terminal_restore(
        observer,
        problem,
        pre_fingerprint,
        pre_score,
        source,
        LnsLifecycleRestoreOutcome::Restored,
        false,
        requested.score,
    );
    Ok(FinalStateResolution {
        report: LnsFinalStateReport {
            policy,
            snapshot_status,
            outcome: LnsFinalStateOutcome::RestoredBestKnown,
        },
        returned_score: expected_pair.score,
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "terminal lifecycle evidence receives explicit captured pre and post scores"
)]
pub(super) fn observe_terminal_restore<P: LnsProblem>(
    observer: &mut dyn LnsLifecycleObserver,
    problem: &P,
    pre_fingerprint: Option<crate::StateFingerprint>,
    pre_score: LnsRestoreScore,
    source: crate::LnsLifecycleRestoreSource,
    outcome: LnsLifecycleRestoreOutcome,
    compensation: bool,
    post_score: LnsRestoreScore,
) {
    observer.on_terminal_restore_outcome(outcome, compensation);
    if !observer.wants_lifecycle_events() {
        return;
    }
    observer.on_lifecycle_event(&LnsLifecycleEvent::TerminalFinalRestore {
        source,
        identity: LnsLifecycleIdentity {
            exploration_restore: None,
            iteration: None,
            neighborhood: None,
            operator_id: None,
            candidate_id: None,
            assignment_fingerprint: None,
            pre_fingerprint,
            post_fingerprint: problem.state_fingerprint(),
            pre_score,
            post_score,
        },
        outcome,
    });
}

fn lifecycle_fingerprint<P: LnsProblem>(
    observer: &dyn LnsLifecycleObserver,
    problem: &P,
) -> Option<crate::StateFingerprint> {
    observer
        .wants_lifecycle_events()
        .then(|| problem.state_fingerprint())
        .flatten()
}

fn missing_pair_error() -> LnsRunError {
    TerminalObjectiveRestoreError {
        primary: ObjectiveRestoreCaptureError::MissingStoredPair,
        compensation: None,
    }
    .into()
}
