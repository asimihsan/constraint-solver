// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Consuming trial capabilities keep refusal recovery behind verified rollback.

use crate::{
    DeclaredTrialRefusal, EvaluatedScore, LnsProblem, LnsRunError, ObjectiveRestoreCaptureError,
    ProposalApplicationContext, StateFingerprint, TrialRefusalEvidence,
};

use super::runtime::{AuthoritativeObjectiveState, ObjectiveRuntimeAuthority, TrialCapture};

/// Only reversible trial roles can enter the trial recovery state machine.
pub(in crate::lns) enum TrialApplication<'application> {
    Lns {
        assignment: &'application crate::RepairAssignment,
        origin: &'application crate::LnsProposalOriginToken,
    },
    PreLns {
        assignment: &'application crate::RepairAssignment,
        origin: &'application crate::PreLnsCandidateOrigin,
    },
}

impl<'application> TrialApplication<'application> {
    fn context(self) -> ProposalApplicationContext<'application> {
        match self {
            Self::Lns { assignment, origin } => ProposalApplicationContext {
                assignment,
                origin: crate::ProposalApplicationOrigin::Lns(origin),
                role: crate::ProposalApplicationRole::LnsTrial,
            },
            Self::PreLns { assignment, origin } => ProposalApplicationContext {
                assignment,
                origin: crate::ProposalApplicationOrigin::PreLns(origin),
                role: crate::ProposalApplicationRole::PreLnsTrial,
            },
        }
    }
}

/// Owns the only solver-side undo value while the candidate is applied.
///
/// Model and objective borrows remain held until a consuming rollback transition.
/// The generic domain still owns undo correctness; restoration is checked before
/// a refused trial can release its report evidence.
#[must_use]
pub(in crate::lns) struct AppliedObjectiveTrial<'trial, 'evaluator, P: LnsProblem> {
    problem: &'trial mut P,
    objective: &'trial mut ObjectiveRuntimeAuthority<'evaluator, P>,
    undo: P::RepairUndo,
    prior_score: &'trial EvaluatedScore,
    prior_fingerprint: Option<StateFingerprint>,
}

/// Each capture result retains its applied transaction until rollback.
#[must_use]
pub(in crate::lns) enum CapturedObjectiveTrial<'trial, 'evaluator, P: LnsProblem> {
    Measured(MeasuredObjectiveTrial<'trial, 'evaluator, P>),
    Refused(RefusedObjectiveTrial<'trial, 'evaluator, P>),
    Failed(FailedObjectiveTrial<'trial, 'evaluator, P>),
}

#[must_use = "a measured trial still owns an applied transaction that must be rolled back"]
pub(in crate::lns) struct MeasuredObjectiveTrial<'trial, 'evaluator, P: LnsProblem> {
    transaction: AppliedObjectiveTrial<'trial, 'evaluator, P>,
    state: AuthoritativeObjectiveState,
}

/// The refusal cause is inaccessible until verified rollback or fatal failure.
#[must_use = "a refused trial must complete rollback verification before recovery"]
pub(in crate::lns) struct RefusedObjectiveTrial<'trial, 'evaluator, P: LnsProblem> {
    transaction: AppliedObjectiveTrial<'trial, 'evaluator, P>,
    refusal: DeclaredTrialRefusal,
}

#[must_use = "a failed trial still owns an applied transaction that must be rolled back"]
pub(in crate::lns) struct FailedObjectiveTrial<'trial, 'evaluator, P: LnsProblem> {
    transaction: AppliedObjectiveTrial<'trial, 'evaluator, P>,
    source: LnsRunError,
}

/// Can only be constructed by consuming an applied transaction's undo value.
struct RolledBackObjectiveTrial<'trial, 'evaluator, P: LnsProblem> {
    problem: &'trial mut P,
    objective: &'trial mut ObjectiveRuntimeAuthority<'evaluator, P>,
    prior_score: &'trial EvaluatedScore,
    prior_fingerprint: Option<StateFingerprint>,
}

/// The only authority for turning a trial refusal into recoverable report facts.
struct VerifiedRestoration;

/// A refusal whose applied transaction was rolled back and verified.
#[must_use = "verified refusal evidence must be retained in the trial report"]
pub(in crate::lns) struct VerifiedTrialRefusal {
    evidence: TrialRefusalEvidence,
}

pub(in crate::lns) struct TrialRefusalRollbackFailure {
    refusal: DeclaredTrialRefusal,
    source: ObjectiveRestoreCaptureError,
}

pub(in crate::lns) struct TrialCaptureRollbackFailure {
    source: LnsRunError,
    restore_verification: Option<ObjectiveRestoreCaptureError>,
}

impl<'trial, 'evaluator, P: LnsProblem> AppliedObjectiveTrial<'trial, 'evaluator, P> {
    pub(in crate::lns) fn apply(
        problem: &'trial mut P,
        objective: &'trial mut ObjectiveRuntimeAuthority<'evaluator, P>,
        application: TrialApplication<'_>,
        prior_score: &'trial EvaluatedScore,
        prior_fingerprint: Option<StateFingerprint>,
    ) -> Self {
        let undo = problem.apply_repair_assignment(application.context());
        Self {
            problem,
            objective,
            undo,
            prior_score,
            prior_fingerprint,
        }
    }

    pub(in crate::lns) fn capture(self) -> CapturedObjectiveTrial<'trial, 'evaluator, P> {
        match self.objective.capture_trial(self.problem) {
            Ok(TrialCapture::Evaluated(state)) => {
                CapturedObjectiveTrial::Measured(MeasuredObjectiveTrial {
                    transaction: self,
                    state,
                })
            }
            Ok(TrialCapture::Refused(refusal)) => {
                CapturedObjectiveTrial::Refused(RefusedObjectiveTrial {
                    transaction: self,
                    refusal,
                })
            }
            Err(source) => CapturedObjectiveTrial::Failed(FailedObjectiveTrial {
                transaction: self,
                source,
            }),
        }
    }

    fn rollback(
        self,
        on_rollback: impl FnOnce(),
    ) -> RolledBackObjectiveTrial<'trial, 'evaluator, P> {
        self.problem.undo_repair_assignment(self.undo);
        on_rollback();
        RolledBackObjectiveTrial {
            problem: self.problem,
            objective: self.objective,
            prior_score: self.prior_score,
            prior_fingerprint: self.prior_fingerprint,
        }
    }
}

impl<P: LnsProblem> RolledBackObjectiveTrial<'_, '_, P> {
    fn verify(self) -> Result<VerifiedRestoration, ObjectiveRestoreCaptureError> {
        // Trial capture never installs a pair. Clone the unchanged authority
        // only when verification is required, after consuming the undo value.
        let prior_current = self.objective.current_pair();
        let prior_best = self.objective.best_pair();
        self.objective.verify_and_reinstall(
            self.problem,
            prior_current,
            prior_best,
            self.prior_score,
            self.prior_fingerprint.as_ref(),
        )?;
        Ok(VerifiedRestoration)
    }
}

impl VerifiedRestoration {
    fn recover_refusal(self, refusal: DeclaredTrialRefusal) -> VerifiedTrialRefusal {
        let Self = self;
        VerifiedTrialRefusal {
            evidence: refusal.into_evidence(),
        }
    }
}

impl VerifiedTrialRefusal {
    pub(in crate::lns) const fn evidence(&self) -> &TrialRefusalEvidence {
        &self.evidence
    }

    pub(in crate::lns) fn into_evidence(self) -> TrialRefusalEvidence {
        self.evidence
    }
}

impl<'evaluator, P: LnsProblem> MeasuredObjectiveTrial<'_, 'evaluator, P> {
    pub(in crate::lns) fn state(&self) -> &AuthoritativeObjectiveState {
        &self.state
    }

    pub(in crate::lns) fn problem(&self) -> &P {
        self.transaction.problem
    }

    pub(in crate::lns) fn objective(&self) -> &ObjectiveRuntimeAuthority<'evaluator, P> {
        self.transaction.objective
    }

    pub(in crate::lns) fn rollback(
        self,
        on_rollback: impl FnOnce(),
    ) -> AuthoritativeObjectiveState {
        let _restored = self.transaction.rollback(on_rollback);
        self.state
    }

    pub(in crate::lns) fn rollback_and_verify(
        self,
        on_rollback: impl FnOnce(),
    ) -> Result<AuthoritativeObjectiveState, ObjectiveRestoreCaptureError> {
        let _verified = self.transaction.rollback(on_rollback).verify()?;
        Ok(self.state)
    }
}

impl<P: LnsProblem> RefusedObjectiveTrial<'_, '_, P> {
    /// Consumes the transaction; refusal evidence is released only on success.
    pub(in crate::lns) fn rollback_and_verify(
        self,
        on_rollback: impl FnOnce(),
    ) -> Result<VerifiedTrialRefusal, TrialRefusalRollbackFailure> {
        match self.transaction.rollback(on_rollback).verify() {
            Ok(verified) => Ok(verified.recover_refusal(self.refusal)),
            Err(source) => Err(TrialRefusalRollbackFailure {
                refusal: self.refusal,
                source,
            }),
        }
    }
}

impl<P: LnsProblem> FailedObjectiveTrial<'_, '_, P> {
    pub(in crate::lns) fn rollback(self, on_rollback: impl FnOnce()) -> LnsRunError {
        let _restored = self.transaction.rollback(on_rollback);
        self.source
    }

    pub(in crate::lns) fn rollback_and_verify(
        self,
        on_rollback: impl FnOnce(),
    ) -> TrialCaptureRollbackFailure {
        TrialCaptureRollbackFailure {
            source: self.source,
            restore_verification: self.transaction.rollback(on_rollback).verify().err(),
        }
    }
}

impl From<TrialRefusalRollbackFailure> for LnsRunError {
    fn from(failure: TrialRefusalRollbackFailure) -> Self {
        Self::TrialRefusalRollback {
            refusal: failure.refusal,
            source: failure.source,
        }
    }
}

impl From<TrialRefusalRollbackFailure> for crate::PreLnsExecutionError {
    fn from(failure: TrialRefusalRollbackFailure) -> Self {
        crate::PreLnsObjectiveTransactionError {
            primary: crate::PreLnsObjectivePrimaryError::TrialCapture {
                source: Box::new(
                    crate::ObjectiveObservationCaptureError::TrialRefused {
                        refusal: failure.refusal,
                    }
                    .into(),
                ),
            },
            restore_verification: Some(failure.source),
        }
        .into()
    }
}

impl From<TrialCaptureRollbackFailure> for crate::PreLnsExecutionError {
    fn from(failure: TrialCaptureRollbackFailure) -> Self {
        crate::PreLnsObjectiveTransactionError {
            primary: crate::PreLnsObjectivePrimaryError::TrialCapture {
                source: Box::new(failure.source),
            },
            restore_verification: failure.restore_verification,
        }
        .into()
    }
}
