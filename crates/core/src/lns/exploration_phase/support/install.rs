// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Selected-trajectory installation and compensation.

use crate::{
    EvaluatedScore, LnsExplorationProbeStepReport, LnsLifecycleObserver,
    LnsLifecycleRestoreOutcome, StateFingerprint,
    lns::{
        ExplorationObjectiveRestoreError, ObjectiveRestoreCaptureError,
        objective_evidence::{
            ObjectiveRuntimeAuthority, StoredObjectiveState, restore_failure_outcome,
        },
        orchestrator::LnsProblem,
        restore_and_verify_root,
    },
};

use super::restore::{root_restore_outcome, verify_restored_fingerprint};

pub(in crate::lns::exploration_phase) enum TrajectoryInstallError {
    State,
    Objective(ExplorationObjectiveRestoreError),
}

#[expect(
    clippy::too_many_arguments,
    reason = "trajectory installation validates its exact selected snapshot"
)]
pub(in crate::lns::exploration_phase) fn install_selected_trajectory<P: LnsProblem>(
    problem: &mut P,
    snapshot: P::StateSnapshot,
    fallback_snapshot: P::StateSnapshot,
    fallback_score: &EvaluatedScore,
    fallback_fingerprint: Option<&StateFingerprint>,
    selected_steps: &[LnsExplorationProbeStepReport],
    expected_score: &EvaluatedScore,
    expected_fingerprint: Option<&StateFingerprint>,
    expected_current: Option<&StoredObjectiveState>,
    expected_best: Option<&StoredObjectiveState>,
    fallback_current: Option<&StoredObjectiveState>,
    fallback_best: Option<&StoredObjectiveState>,
    phase_instance_ordinal: u64,
    trajectory_ordinal: u64,
    observer: &mut dyn LnsLifecycleObserver,
    objective_authority: &mut ObjectiveRuntimeAuthority<'_, P>,
) -> Result<(), TrajectoryInstallError> {
    if objective_authority.is_enabled()
        && (expected_current.is_none()
            || expected_best.is_none()
            || fallback_current.is_none()
            || fallback_best.is_none())
    {
        return Err(TrajectoryInstallError::Objective(
            ExplorationObjectiveRestoreError {
                primary: ObjectiveRestoreCaptureError::MissingStoredPair,
                compensation: None,
            },
        ));
    }
    let selected_origins = selected_steps
        .iter()
        .filter_map(|step| {
            step.candidate_evaluations
                .iter()
                .find(|candidate| candidate.selected())
                .map(|candidate| candidate.proposal_origin.clone())
        })
        .collect::<Vec<_>>();
    let reserved = observer.reserve_trajectory_installation(
        phase_instance_ordinal,
        trajectory_ordinal,
        &selected_origins,
    );
    if !objective_authority.is_enabled() {
        return install_score_only(
            problem,
            snapshot,
            fallback_snapshot,
            expected_score,
            expected_fingerprint,
            fallback_score,
            fallback_fingerprint,
            reserved.as_ref(),
            phase_instance_ordinal,
            trajectory_ordinal,
            observer,
        );
    }

    let result = restore_objective(
        problem,
        snapshot,
        expected_current,
        expected_fingerprint,
        objective_authority,
    );
    let outcome = result.as_ref().map_or_else(restore_failure_outcome, |()| {
        LnsLifecycleRestoreOutcome::Restored
    });
    observer.complete_trajectory_installation(
        reserved.as_ref(),
        phase_instance_ordinal,
        trajectory_ordinal,
        outcome,
    );
    let Err(primary) = result else {
        objective_authority.install_pairs(expected_current.cloned(), expected_best.cloned());
        return Ok(());
    };
    let compensation = observer.reserve_searchable_restore(
        crate::SearchableRestoreKind::Compensation,
        crate::SearchStateAuthority::LiveCurrent,
    );
    let recovery = restore_objective(
        problem,
        fallback_snapshot,
        fallback_current,
        fallback_fingerprint,
        objective_authority,
    );
    let compensation_outcome = recovery
        .as_ref()
        .map_or_else(restore_failure_outcome, |()| {
            objective_authority.install_pairs(fallback_current.cloned(), fallback_best.cloned());
            LnsLifecycleRestoreOutcome::CompensatedPreviousState
        });
    observer.complete_searchable_restore(compensation.as_ref(), compensation_outcome);
    Err(TrajectoryInstallError::Objective(
        ExplorationObjectiveRestoreError {
            primary,
            compensation: recovery.err(),
        },
    ))
}

#[expect(
    clippy::too_many_arguments,
    reason = "score-only restoration verifies exact before and after authority"
)]
fn install_score_only<P: LnsProblem>(
    problem: &mut P,
    snapshot: P::StateSnapshot,
    fallback_snapshot: P::StateSnapshot,
    expected_score: &EvaluatedScore,
    expected_fingerprint: Option<&StateFingerprint>,
    fallback_score: &EvaluatedScore,
    fallback_fingerprint: Option<&StateFingerprint>,
    reserved: Option<&crate::SearchStateVisitIdentity>,
    phase_instance_ordinal: u64,
    trajectory_ordinal: u64,
    observer: &mut dyn LnsLifecycleObserver,
) -> Result<(), TrajectoryInstallError> {
    let result = restore_and_verify_root(problem, snapshot, expected_score, expected_fingerprint);
    observer.complete_trajectory_installation(
        reserved,
        phase_instance_ordinal,
        trajectory_ordinal,
        root_restore_outcome(&result, LnsLifecycleRestoreOutcome::Restored),
    );
    if result.is_ok() {
        return Ok(());
    }
    let compensation = observer.reserve_searchable_restore(
        crate::SearchableRestoreKind::Compensation,
        crate::SearchStateAuthority::LiveCurrent,
    );
    let recovery = restore_and_verify_root(
        problem,
        fallback_snapshot,
        fallback_score,
        fallback_fingerprint,
    );
    observer.complete_searchable_restore(
        compensation.as_ref(),
        root_restore_outcome(
            &recovery,
            LnsLifecycleRestoreOutcome::CompensatedPreviousState,
        ),
    );
    // The phase caller verifies the live root before resuming ordinary search
    // or publishing the terminal state. This is a score-only refusal.
    Err(TrajectoryInstallError::State)
}

fn restore_objective<P: LnsProblem>(
    problem: &mut P,
    snapshot: P::StateSnapshot,
    expected_pair: Option<&StoredObjectiveState>,
    fingerprint: Option<&StateFingerprint>,
    objective_authority: &mut ObjectiveRuntimeAuthority<'_, P>,
) -> Result<(), ObjectiveRestoreCaptureError> {
    let expected = expected_pair.ok_or(ObjectiveRestoreCaptureError::MissingStoredPair)?;
    problem.restore_state(snapshot)?;
    let actual = objective_authority
        .capture_restored_pair(problem)?
        .ok_or(ObjectiveRestoreCaptureError::MissingStoredPair)?;
    ObjectiveRuntimeAuthority::<P>::compare_restored_pair(&actual, expected)?;
    verify_restored_fingerprint(problem, fingerprint)
}
