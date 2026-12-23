// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License,
// v. 2.0. If a copy of the MPL was not distributed with this file, You can
// obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Backend-neutral evaluation of caller-owned actions from one exact root.

use thiserror::Error;

use crate::{LnsProblem, LnsStateRestoreError, StateFingerprint};

/// The minimal domain contract required for exact same-root branch sweeps.
///
/// A snapshot must be a complete, independently cloneable representation of
/// every mutable value that can affect an action or its evaluation. Restore
/// must leave the problem unchanged when it returns an error, and a successful
/// restore must recreate the supplied snapshot exactly. The fingerprint is a
/// stable identity for the accepted state and is checked after every restore.
/// This contract deliberately does not require a solver score, repair
/// assignment, or LNS orchestration API.
pub trait SameRootProblem {
    /// Complete domain-owned snapshot.
    type StateSnapshot: Clone;

    /// Captures a complete snapshot, when exact restoration is supported.
    fn same_root_snapshot(&self) -> Option<Self::StateSnapshot>;

    /// Restores one independently owned snapshot.
    fn same_root_restore(
        &mut self,
        snapshot: Self::StateSnapshot,
    ) -> Result<(), LnsStateRestoreError>;

    /// Returns the stable identity of the current accepted state.
    fn same_root_fingerprint(&self) -> Option<StateFingerprint>;
}

impl<P: LnsProblem> SameRootProblem for P {
    type StateSnapshot = P::StateSnapshot;

    fn same_root_snapshot(&self) -> Option<Self::StateSnapshot> {
        LnsProblem::snapshot_state(self)
    }

    fn same_root_restore(
        &mut self,
        snapshot: Self::StateSnapshot,
    ) -> Result<(), LnsStateRestoreError> {
        LnsProblem::restore_state(self, snapshot)
    }

    fn same_root_fingerprint(&self) -> Option<StateFingerprint> {
        LnsProblem::state_fingerprint(self)
    }
}

/// The restore boundary at which a same-root sweep failed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SameRootRestorePhase {
    /// Restoration immediately before the action at this input index.
    BeforeAction(usize),
    /// Restoration immediately after the action at this input index.
    AfterAction(usize),
    /// The final restoration performed before returning the sweep.
    Final,
}

/// Failure while capturing or restoring the exact root of a same-root sweep.
#[derive(Debug, Error, Eq, PartialEq)]
pub enum SameRootBranchError {
    /// The problem did not provide a complete snapshot.
    #[error("same-root sweep requires a complete state snapshot")]
    SnapshotUnavailable,
    /// The problem did not provide a state fingerprint.
    #[error("same-root sweep requires a state fingerprint")]
    FingerprintUnavailable,
    /// The domain rejected or did not support restoration.
    #[error("same-root {phase:?} restore failed: {error:?}")]
    Restore {
        /// Restore boundary that failed.
        phase: SameRootRestorePhase,
        /// Domain restore failure.
        error: LnsStateRestoreError,
    },
    /// Restoration returned successfully but did not recreate the root score.
    #[error("same-root {phase:?} restore score mismatch")]
    ScoreMismatch {
        /// Restore boundary that failed verification.
        phase: SameRootRestorePhase,
        /// Score captured for the root.
        expected: crate::EvaluatedScore,
        /// Score observed after restoration.
        actual: crate::EvaluatedScore,
    },
    /// Restoration returned successfully but did not recreate the root.
    #[error(
        "same-root {phase:?} restore fingerprint mismatch: expected {expected}, got {actual:?}"
    )]
    FingerprintMismatch {
        /// Restore boundary that failed verification.
        phase: SameRootRestorePhase,
        /// Fingerprint captured for the root.
        expected: StateFingerprint,
        /// Fingerprint observed after restoration.
        actual: Option<StateFingerprint>,
    },
    /// A fatal post-action error and the attempted final-root recovery result.
    ///
    /// When `recovery` is [`SameRootRecovery::Failed`], the problem must be
    /// treated as unusable: neither the root nor a safe continuation is proven.
    /// When it is [`SameRootRecovery::Restored`], the primary action error is
    /// still returned, but the root is proven restored for safe caller cleanup.
    #[error("same-root post-action failure: {primary:?}; final recovery: {recovery:?}")]
    Recovery {
        /// The original after-action restore, score, or fingerprint failure.
        primary: Box<Self>,
        /// Result of the independent final recovery attempt.
        recovery: SameRootRecovery,
    },
}

/// Result of attempting to restore a root after a fatal post-action failure.
#[derive(Debug, Eq, PartialEq)]
pub enum SameRootRecovery {
    /// The final independent snapshot restore and verification succeeded.
    Restored,
    /// Recovery failed; the contained error describes why the state is unusable.
    Failed(Box<SameRootBranchError>),
}

/// Classification of the problem state after a same-root evaluator error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SameRootStateClassification {
    /// No callback ran and the evaluator did not mutate the problem.
    UnchangedBeforeCallbacks,
    /// The captured root is proven, including restore errors that preserve the prior state.
    RootProven,
    /// The evaluator cannot prove which accepted state is installed.
    Unusable,
}

impl SameRootBranchError {
    /// Classifies the problem state after this error.
    #[must_use]
    pub const fn state_classification(&self) -> SameRootStateClassification {
        match self {
            Self::SnapshotUnavailable | Self::FingerprintUnavailable => {
                SameRootStateClassification::UnchangedBeforeCallbacks
            }
            Self::Restore {
                phase: SameRootRestorePhase::BeforeAction(_) | SameRootRestorePhase::Final,
                ..
            }
            | Self::Recovery {
                recovery: SameRootRecovery::Restored,
                ..
            } => SameRootStateClassification::RootProven,
            Self::Restore {
                phase: SameRootRestorePhase::AfterAction(_),
                ..
            }
            | Self::ScoreMismatch { .. }
            | Self::FingerprintMismatch { .. }
            | Self::Recovery {
                recovery: SameRootRecovery::Failed(_),
                ..
            } => SameRootStateClassification::Unusable,
        }
    }

    /// Returns whether the evaluator proved that the problem is back at its root.
    #[must_use]
    pub const fn state_is_proven_root(&self) -> bool {
        matches!(
            self.state_classification(),
            SameRootStateClassification::RootProven
        )
    }
}

/// Outcome aligned with one caller-supplied action.
#[derive(Debug, Eq, PartialEq)]
pub enum SameRootBranchOutcome<Output, ApplyError, EvaluationError> {
    /// The action was applied and evaluated successfully.
    Evaluated(Output),
    /// The action could not be applied. The evaluator still restores the root.
    ApplyError(ApplyError),
    /// The action was applied but evaluation failed. The evaluator still restores the root.
    EvaluationError(EvaluationError),
}

/// Evaluates every action from one exact root and leaves the problem at that root.
///
/// The action and evaluation callbacks are deliberately caller-owned: this API
/// does not know about neighborhoods, repair backends, objectives, or assignment
/// types. For each input action it restores the captured root, invokes `apply`,
/// invokes `evaluate` only when application succeeds, then restores and verifies
/// the root before moving to the next action. Apply and evaluation failures are
/// returned in input order and do not abort later actions. A restore or root
/// verification failure aborts the sweep because subsequent outcomes would no
/// longer have a common root. A fatal after-action restore, score, or fingerprint
/// failure triggers one independent final recovery attempt; inspect
/// [`SameRootBranchError::state_is_proven_root`] before touching the problem
/// after an error.
///
/// `LnsProblem::StateSnapshot::clone` must produce a complete independent copy;
/// the evaluator clones that root before each restore and never lends snapshot
/// storage to a callback. The function never commits an action. Callers that
/// want to install one selected action must do so separately after this function
/// returns, using their own domain transaction. Callbacks may have external
/// side effects; only the `problem` state is restored, so those effects are the
/// caller's responsibility. Callback panics are not caught and may leave the
/// problem mutated; callbacks must not panic when root recovery is required.
/// `problem` is exclusively borrowed during the callbacks, so the operation is
/// not thread-safe by itself; callers must provide their own synchronization.
/// Determinism is the responsibility of the callbacks and the problem
/// implementation.
pub fn evaluate_same_root_branches<
    P,
    Action,
    Output,
    ApplyError,
    EvaluationError,
    Apply,
    Evaluate,
>(
    problem: &mut P,
    actions: &[Action],
    apply: Apply,
    evaluate: Evaluate,
) -> Result<Vec<SameRootBranchOutcome<Output, ApplyError, EvaluationError>>, SameRootBranchError>
where
    P: LnsProblem,
    Apply: FnMut(&mut P, &Action) -> Result<(), ApplyError>,
    Evaluate: FnMut(&mut P, &Action) -> Result<Output, EvaluationError>,
{
    evaluate_same_root_branches_with_verifier(
        problem,
        actions,
        apply,
        evaluate,
        |root_problem| Ok(LnsProblem::current_score(root_problem)),
        |restored_problem, expected_score, phase| {
            let actual = restored_problem.current_score();
            if actual == *expected_score {
                Ok(())
            } else {
                Err(SameRootBranchError::ScoreMismatch {
                    phase,
                    expected: expected_score.clone(),
                    actual,
                })
            }
        },
    )
}

/// Evaluates caller-owned actions from one exact root without requiring a
/// solver score or LNS repair API.
///
/// This is the reusable primitive for domains that can provide only a
/// complete cloneable snapshot, exact restoration, and stable fingerprint.
/// It restores and verifies the root before and after every action and once at
/// termination. Apply and evaluation failures remain aligned with their input
/// actions; restore or fingerprint failures abort the sweep using the same
/// recovery classification as [`evaluate_same_root_branches`].
///
/// The function never commits an action. Callers that want to install one
/// selected action must do so separately after the sweep. Callback side
/// effects outside `problem` are not rolled back; callback panics are not
/// caught and may leave the problem mutated. The problem is exclusively
/// borrowed during callbacks, so callers provide synchronization, and
/// callback determinism is their responsibility.
pub fn evaluate_same_root_branches_narrow<
    P,
    Action,
    Output,
    ApplyError,
    EvaluationError,
    Apply,
    Evaluate,
>(
    problem: &mut P,
    actions: &[Action],
    apply: Apply,
    evaluate: Evaluate,
) -> Result<Vec<SameRootBranchOutcome<Output, ApplyError, EvaluationError>>, SameRootBranchError>
where
    P: SameRootProblem,
    Apply: FnMut(&mut P, &Action) -> Result<(), ApplyError>,
    Evaluate: FnMut(&mut P, &Action) -> Result<Output, EvaluationError>,
{
    evaluate_same_root_branches_with_verifier(
        problem,
        actions,
        apply,
        evaluate,
        |_| Ok(()),
        |_, (), _| Ok(()),
    )
}

fn evaluate_same_root_branches_with_verifier<
    P,
    Action,
    Output,
    ApplyError,
    EvaluationError,
    Apply,
    Evaluate,
    RootContext,
    Setup,
    Verify,
>(
    problem: &mut P,
    actions: &[Action],
    mut apply: Apply,
    mut evaluate: Evaluate,
    mut setup: Setup,
    mut verify: Verify,
) -> Result<Vec<SameRootBranchOutcome<Output, ApplyError, EvaluationError>>, SameRootBranchError>
where
    P: SameRootProblem,
    Apply: FnMut(&mut P, &Action) -> Result<(), ApplyError>,
    Evaluate: FnMut(&mut P, &Action) -> Result<Output, EvaluationError>,
    Setup: FnMut(&P) -> Result<RootContext, SameRootBranchError>,
    Verify: FnMut(&P, &RootContext, SameRootRestorePhase) -> Result<(), SameRootBranchError>,
{
    let root_snapshot = problem
        .same_root_snapshot()
        .ok_or(SameRootBranchError::SnapshotUnavailable)?;
    // Preserve the scored setup order: snapshot, root context (score),
    // then fingerprint. The narrow setup is a no-op, so it captures only its
    // fingerprint after the snapshot.
    let root_context = setup(problem)?;
    let root_fingerprint = problem
        .same_root_fingerprint()
        .ok_or(SameRootBranchError::FingerprintUnavailable)?;
    let mut outcomes = Vec::with_capacity(actions.len());

    for (index, action) in actions.iter().enumerate() {
        restore_and_verify_narrow(
            problem,
            root_snapshot.clone(),
            &root_fingerprint,
            &root_context,
            SameRootRestorePhase::BeforeAction(index),
            &mut verify,
        )?;

        let outcome = match apply(problem, action) {
            Ok(()) => match evaluate(problem, action) {
                Ok(output) => SameRootBranchOutcome::Evaluated(output),
                Err(error) => SameRootBranchOutcome::EvaluationError(error),
            },
            Err(error) => SameRootBranchOutcome::ApplyError(error),
        };
        outcomes.push(outcome);

        if let Err(primary) = restore_and_verify_narrow(
            problem,
            root_snapshot.clone(),
            &root_fingerprint,
            &root_context,
            SameRootRestorePhase::AfterAction(index),
            &mut verify,
        ) {
            return Err(recover_after_action_failure_narrow(
                problem,
                root_snapshot,
                &root_fingerprint,
                &root_context,
                primary,
                &mut verify,
            ));
        }
    }

    restore_and_verify_narrow(
        problem,
        root_snapshot,
        &root_fingerprint,
        &root_context,
        SameRootRestorePhase::Final,
        &mut verify,
    )?;
    Ok(outcomes)
}

fn restore_and_verify_narrow<P, RootContext, Verify>(
    problem: &mut P,
    snapshot: <P as SameRootProblem>::StateSnapshot,
    expected_fingerprint: &StateFingerprint,
    root_context: &RootContext,
    phase: SameRootRestorePhase,
    verify: &mut Verify,
) -> Result<(), SameRootBranchError>
where
    P: SameRootProblem,
    Verify: FnMut(&P, &RootContext, SameRootRestorePhase) -> Result<(), SameRootBranchError>,
{
    problem
        .same_root_restore(snapshot)
        .map_err(|error| SameRootBranchError::Restore { phase, error })?;
    // Keep the scored ordering: a score mismatch is authoritative
    // before the optional fingerprint check. The narrow verifier is a no-op.
    (*verify)(problem, root_context, phase)?;
    let actual = problem.same_root_fingerprint();
    if actual.as_ref() != Some(expected_fingerprint) {
        return Err(SameRootBranchError::FingerprintMismatch {
            phase,
            expected: expected_fingerprint.clone(),
            actual,
        });
    }
    Ok(())
}

fn recover_after_action_failure_narrow<P, RootContext, Verify>(
    problem: &mut P,
    snapshot: <P as SameRootProblem>::StateSnapshot,
    expected_fingerprint: &StateFingerprint,
    root_context: &RootContext,
    primary: SameRootBranchError,
    verify: &mut Verify,
) -> SameRootBranchError
where
    P: SameRootProblem,
    Verify: FnMut(&P, &RootContext, SameRootRestorePhase) -> Result<(), SameRootBranchError>,
{
    let recovery = match restore_and_verify_narrow(
        problem,
        snapshot,
        expected_fingerprint,
        root_context,
        SameRootRestorePhase::Final,
        verify,
    ) {
        Ok(()) => SameRootRecovery::Restored,
        Err(error) => SameRootRecovery::Failed(Box::new(error)),
    };
    SameRootBranchError::Recovery {
        primary: Box::new(primary),
        recovery,
    }
}

#[cfg(test)]
#[path = "same_root/tests.rs"]
mod tests;
