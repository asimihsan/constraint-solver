// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exploration-root restore and objective-pair compensation.

use crate::{
    EvaluatedScore, LnsExplorationRestoreIdentity, LnsLifecycleEvent, LnsLifecycleIdentity,
    LnsLifecycleObserver, LnsLifecycleRestoreOutcome, LnsRestoreScore, LnsStateRestoreError,
    StateFingerprint,
    lns::{
        ExplorationObjectiveRestoreError, ObjectiveRestoreCaptureError,
        RootRestoreVerificationError,
        objective_evidence::{
            ObjectiveRuntimeAuthority, StoredObjectiveState, restore_failure_outcome,
        },
        orchestrator::LnsProblem,
        restore_and_verify_root,
    },
};

pub(in crate::lns::exploration_phase) enum ExplorationRootRestoreError {
    State(LnsStateRestoreError),
    Objective(ExplorationObjectiveRestoreError),
}

#[expect(
    clippy::too_many_arguments,
    reason = "restore validation keeps requested phase, trajectory, domain, and objective state explicit"
)]
pub(in crate::lns::exploration_phase) fn restore_root<P: LnsProblem>(
    problem: &mut P,
    snapshot: P::StateSnapshot,
    expected_score: &EvaluatedScore,
    expected_fingerprint: Option<&StateFingerprint>,
    expected_current: Option<&StoredObjectiveState>,
    expected_best: Option<&StoredObjectiveState>,
    phase_kind: crate::lns::LnsExplorationPhaseKind,
    phase_instance_ordinal: u64,
    trajectory_ordinal: Option<u64>,
    iteration: u64,
    observer: &mut dyn LnsLifecycleObserver,
    objective_authority: &mut ObjectiveRuntimeAuthority<'_, P>,
) -> Result<(), ExplorationRootRestoreError> {
    if !objective_authority.is_enabled() {
        return restore_root_without_objectives(
            problem,
            snapshot,
            expected_score,
            expected_fingerprint,
            phase_kind,
            phase_instance_ordinal,
            trajectory_ordinal,
            iteration,
            observer,
        )
        .map_err(ExplorationRootRestoreError::State);
    }
    let (Some(required_current), Some(required_best)) = (expected_current, expected_best) else {
        return Err(ExplorationRootRestoreError::Objective(
            ExplorationObjectiveRestoreError {
                primary: ObjectiveRestoreCaptureError::MissingStoredPair,
                compensation: None,
            },
        ));
    };
    let (Some(prior_current), Some(prior_best)) = (
        objective_authority.current_pair(),
        objective_authority.best_pair(),
    ) else {
        return Err(ExplorationRootRestoreError::Objective(
            ExplorationObjectiveRestoreError {
                primary: ObjectiveRestoreCaptureError::MissingStoredPair,
                compensation: None,
            },
        ));
    };
    restore_root_with_objectives(
        problem,
        snapshot,
        restore_identity(
            phase_kind,
            phase_instance_ordinal,
            trajectory_ordinal,
            expected_fingerprint,
            expected_score,
        ),
        required_current,
        required_best,
        prior_current,
        prior_best,
        iteration,
        observer,
        objective_authority,
    )
    .map_err(ExplorationRootRestoreError::Objective)
}

#[expect(
    clippy::too_many_arguments,
    reason = "the requested and previous objective pairs retain distinct restore roles"
)]
fn restore_root_with_objectives<P: LnsProblem>(
    problem: &mut P,
    snapshot: P::StateSnapshot,
    identity: LnsExplorationRestoreIdentity,
    required_current: &StoredObjectiveState,
    required_best: &StoredObjectiveState,
    prior_current: StoredObjectiveState,
    prior_best: StoredObjectiveState,
    iteration: u64,
    observer: &mut dyn LnsLifecycleObserver,
    authority: &mut ObjectiveRuntimeAuthority<'_, P>,
) -> Result<(), ExplorationObjectiveRestoreError> {
    let fallback_snapshot = problem.snapshot_state();
    let pre_score = LnsRestoreScore::Observed(prior_current.score.clone());
    let pre_fingerprint = problem.state_fingerprint();
    let reserved = observer.reserve_searchable_restore(
        crate::SearchableRestoreKind::ExplorationRoot,
        crate::SearchStateAuthority::TrajectoryLocal,
    );
    let requested = authority.restore_observed(
        problem,
        Some(snapshot),
        &pre_score,
        required_current,
        identity.requested_fingerprint.as_ref(),
    );
    let outcome = match &requested.verification {
        Ok(()) => {
            authority.install_pairs(Some(required_current.clone()), Some(required_best.clone()));
            LnsLifecycleRestoreOutcome::Restored
        }
        Err(error) => restore_failure_outcome(error),
    };
    let post_fingerprint = problem.state_fingerprint();
    observer.complete_searchable_restore(reserved.as_ref(), outcome);
    let compensation_identity = LnsExplorationRestoreIdentity {
        requested_fingerprint: pre_fingerprint.clone(),
        requested_score: prior_current.score.clone(),
        ..identity.clone()
    };
    observe_restore(
        observer,
        iteration,
        pre_score,
        pre_fingerprint,
        requested.score.clone(),
        post_fingerprint.clone(),
        outcome,
        identity,
    );
    let Err(primary) = requested.verification else {
        return Ok(());
    };

    let compensation = observer.reserve_searchable_restore(
        crate::SearchableRestoreKind::Compensation,
        crate::SearchStateAuthority::TrajectoryLocal,
    );
    let recovery = authority.restore_observed(
        problem,
        fallback_snapshot,
        &requested.score,
        &prior_current,
        compensation_identity.requested_fingerprint.as_ref(),
    );
    let compensation_outcome = match &recovery.verification {
        Ok(()) => {
            authority.install_pairs(Some(prior_current), Some(prior_best));
            LnsLifecycleRestoreOutcome::CompensatedPreviousState
        }
        Err(error) => restore_failure_outcome(error),
    };
    observer.complete_searchable_restore(compensation.as_ref(), compensation_outcome);
    observe_restore(
        observer,
        iteration,
        requested.score,
        post_fingerprint,
        recovery.score,
        problem.state_fingerprint(),
        compensation_outcome,
        compensation_identity,
    );
    Err(ExplorationObjectiveRestoreError {
        primary,
        compensation: recovery.verification.err(),
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "legacy restore evidence keeps requested phase, trajectory, and domain state explicit"
)]
fn restore_root_without_objectives<P: LnsProblem>(
    problem: &mut P,
    snapshot: P::StateSnapshot,
    expected_score: &EvaluatedScore,
    expected_fingerprint: Option<&StateFingerprint>,
    phase_kind: crate::lns::LnsExplorationPhaseKind,
    phase_instance_ordinal: u64,
    trajectory_ordinal: Option<u64>,
    iteration: u64,
    observer: &mut dyn LnsLifecycleObserver,
) -> Result<(), LnsStateRestoreError> {
    let reserved = observer.reserve_searchable_restore(
        crate::SearchableRestoreKind::ExplorationRoot,
        crate::SearchStateAuthority::TrajectoryLocal,
    );
    let fallback_snapshot = problem.snapshot_state();
    let pre_score = problem.current_score();
    let pre_fingerprint = problem.state_fingerprint();
    let result = restore_and_verify_root(problem, snapshot, expected_score, expected_fingerprint);
    let outcome = root_restore_outcome(&result, LnsLifecycleRestoreOutcome::Restored);
    let identity = restore_identity(
        phase_kind,
        phase_instance_ordinal,
        trajectory_ordinal,
        expected_fingerprint,
        expected_score,
    );
    observer.complete_searchable_restore(reserved.as_ref(), outcome);
    observe_restore(
        observer,
        iteration,
        pre_score.clone().into(),
        pre_fingerprint.clone(),
        problem.current_score().into(),
        problem.state_fingerprint(),
        outcome,
        identity,
    );
    if outcome == LnsLifecycleRestoreOutcome::Restored {
        return Ok(());
    }

    let compensation_pre_score = problem.current_score();
    let compensation_pre_fingerprint = problem.state_fingerprint();
    let compensation_reserved = observer.reserve_searchable_restore(
        crate::SearchableRestoreKind::Compensation,
        crate::SearchStateAuthority::TrajectoryLocal,
    );
    let compensation_outcome =
        fallback_snapshot.map_or(LnsLifecycleRestoreOutcome::NotAttempted, |fallback| {
            let recovery =
                restore_and_verify_root(problem, fallback, &pre_score, pre_fingerprint.as_ref());
            root_restore_outcome(
                &recovery,
                LnsLifecycleRestoreOutcome::CompensatedPreviousState,
            )
        });
    observer.complete_searchable_restore(compensation_reserved.as_ref(), compensation_outcome);
    observe_restore(
        observer,
        iteration,
        compensation_pre_score.into(),
        compensation_pre_fingerprint,
        problem.current_score().into(),
        problem.state_fingerprint(),
        compensation_outcome,
        restore_identity(
            phase_kind,
            phase_instance_ordinal,
            trajectory_ordinal,
            pre_fingerprint.as_ref(),
            &pre_score,
        ),
    );
    Err(LnsStateRestoreError::Rejected)
}

pub(super) fn root_restore_outcome(
    result: &Result<(), RootRestoreVerificationError>,
    verified: LnsLifecycleRestoreOutcome,
) -> LnsLifecycleRestoreOutcome {
    match result {
        Ok(()) => verified,
        Err(RootRestoreVerificationError::Restore(LnsStateRestoreError::Unsupported)) => {
            LnsLifecycleRestoreOutcome::Unsupported
        }
        Err(RootRestoreVerificationError::Restore(LnsStateRestoreError::Rejected)) => {
            LnsLifecycleRestoreOutcome::Rejected
        }
        Err(RootRestoreVerificationError::ScoreMismatch { .. }) => {
            LnsLifecycleRestoreOutcome::ScoreMismatch
        }
        Err(RootRestoreVerificationError::FingerprintMismatch { .. }) => {
            LnsLifecycleRestoreOutcome::FingerprintMismatch
        }
    }
}

pub(super) fn verify_restored_fingerprint(
    problem: &impl LnsProblem,
    expected: Option<&StateFingerprint>,
) -> Result<(), ObjectiveRestoreCaptureError> {
    if expected.is_some() && problem.state_fingerprint().as_ref() != expected {
        return Err(ObjectiveRestoreCaptureError::FingerprintMismatch);
    }
    Ok(())
}

fn restore_identity(
    phase_kind: crate::lns::LnsExplorationPhaseKind,
    phase_instance_ordinal: u64,
    trajectory_ordinal: Option<u64>,
    fingerprint: Option<&StateFingerprint>,
    score: &EvaluatedScore,
) -> LnsExplorationRestoreIdentity {
    LnsExplorationRestoreIdentity {
        phase_kind,
        phase_instance_ordinal,
        trajectory_ordinal,
        requested_fingerprint: fingerprint.cloned(),
        requested_score: score.clone(),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "lifecycle event receives already-captured pre/post authority without rescoring"
)]
fn observe_restore(
    observer: &mut dyn LnsLifecycleObserver,
    iteration: u64,
    pre_score: LnsRestoreScore,
    pre_fingerprint: Option<StateFingerprint>,
    post_score: LnsRestoreScore,
    post_fingerprint: Option<StateFingerprint>,
    outcome: LnsLifecycleRestoreOutcome,
    restore_identity: LnsExplorationRestoreIdentity,
) {
    if observer.wants_lifecycle_events() {
        observer.on_lifecycle_event(&LnsLifecycleEvent::ExplorationRootRestore {
            identity: LnsLifecycleIdentity {
                exploration_restore: Some(restore_identity),
                iteration: Some(iteration),
                neighborhood: None,
                operator_id: None,
                candidate_id: None,
                assignment_fingerprint: None,
                pre_fingerprint,
                post_fingerprint,
                pre_score,
                post_score,
            },
            outcome,
        });
    }
}
