// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Objective-state capture at authoritative LNS scoring seams.

#[path = "objective_evidence/refusal.rs"]
mod refusal;
#[path = "objective_evidence/runtime.rs"]
mod runtime;
#[path = "objective_evidence/trial.rs"]
mod trial;

pub use refusal::{
    DeclaredTrialRefusal, ObjectiveEvaluationFailure, TrialMeasurement, TrialRefusalEvidence,
};

use thiserror::Error;

use crate::{EvaluatedScore, ObjectiveObservationSnapshot, ValidatedObjectiveObservationContract};

use super::LnsProblem;

pub(in crate::lns) use runtime::{
    AuthoritativeObjectiveState, ObjectiveRuntimeAuthority, StoredObjectiveState,
};
pub(in crate::lns) use trial::{
    AppliedObjectiveTrial, CapturedObjectiveTrial, TrialApplication, VerifiedTrialRefusal,
};

/// One atomic authoritative score and its exact normalized objective ledger.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EvaluatedObjectiveState {
    /// Authoritative score used by LNS decisions.
    pub score: EvaluatedScore,
    /// Role-neutral immutable objective snapshot from the same evaluation.
    pub snapshot: ObjectiveObservationSnapshot,
}

/// Caller-owned objective capture failed at an authoritative scoring seam.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum ObjectiveObservationCaptureError {
    /// The evaluator failed with its complete typed cause; fatal at every seam.
    #[error(transparent)]
    TypedEvaluationFailed(#[from] ObjectiveEvaluationFailure),
    /// An applied trial lies outside the evaluator's explicitly declared domain.
    ///
    /// Only trial callers may recover, after successful rollback verification.
    #[error("objective trial was not measured: {refusal}")]
    TrialRefused {
        /// Producer-only declaration with the complete original cause.
        refusal: DeclaredTrialRefusal,
    },
    /// The domain evaluator could not produce an exact score/snapshot pair.
    #[error("objective-state evaluator failed: {reason}")]
    EvaluationFailed {
        /// Stable diagnostic suitable for run-failure evidence.
        reason: String,
    },
}

/// Selected-step verification failed before any LNS state was committed.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum SelectedCommitCaptureError {
    /// The selected-step evaluator failed after application.
    #[error("selected-step objective capture failed: {source}")]
    Capture {
        /// Caller-owned evaluator failure.
        source: ObjectiveObservationCaptureError,
    },
    /// The selected-step ledger was invalid for its returned score.
    #[error("selected-step objective ledger was invalid: {source}")]
    InvalidLedger {
        /// Exact ledger validation failure.
        source: crate::ObjectiveObservationValidationError,
    },
    /// An enabled trial did not retain its validated objective snapshot.
    #[error("selected-step trial objective snapshot is missing")]
    MissingTrialSnapshot,
    /// Reapplication produced a different authoritative score than the trial.
    #[error("selected-step score differs from validated trial score")]
    ScoreMismatch,
    /// Reapplication produced different snapshot bytes than the trial.
    #[error("selected-step objective snapshot differs from validated trial snapshot")]
    SnapshotMismatch,
}

/// Objective-pair verification failure after an exploration state restore.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum ObjectiveRestoreCaptureError {
    /// The requested domain restore is unsupported.
    #[error("objective restore is unsupported by the domain")]
    RestoreUnsupported,
    /// The domain rejected the requested restore.
    #[error("objective restore was rejected by the domain")]
    RestoreRejected,
    /// No prior domain snapshot was available for required compensation.
    #[error("objective restore compensation snapshot is unavailable")]
    CompensationSnapshotUnavailable,
    /// An enabled restore target did not retain its required atomic pair.
    #[error("enabled objective restore target is missing its stored pair")]
    MissingStoredPair,
    /// The evaluator failed after the domain restore succeeded.
    #[error("restore objective capture failed: {source}")]
    Capture {
        /// Caller-owned evaluator failure.
        source: ObjectiveObservationCaptureError,
    },
    /// The restored ledger was invalid for its score.
    #[error("restore objective ledger was invalid: {source}")]
    InvalidLedger {
        /// Exact ledger validation failure.
        source: crate::ObjectiveObservationValidationError,
    },
    /// The restored score differed from the requested stored pair.
    #[error("restored objective score differs from requested score")]
    ScoreMismatch,
    /// The restored snapshot differed from the requested stored pair.
    #[error("restored objective snapshot differs from requested snapshot")]
    SnapshotMismatch,
    /// Restored domain fingerprint differed from the requested state.
    #[error("restored state fingerprint differs from requested fingerprint")]
    FingerprintMismatch,
}

pub(in crate::lns) const fn restore_failure_outcome(
    error: &ObjectiveRestoreCaptureError,
) -> crate::LnsLifecycleRestoreOutcome {
    use crate::LnsLifecycleRestoreOutcome as Outcome;
    match error {
        ObjectiveRestoreCaptureError::RestoreUnsupported => Outcome::Unsupported,
        ObjectiveRestoreCaptureError::RestoreRejected => Outcome::Rejected,
        ObjectiveRestoreCaptureError::CompensationSnapshotUnavailable => Outcome::NotAttempted,
        ObjectiveRestoreCaptureError::MissingStoredPair
        | ObjectiveRestoreCaptureError::Capture { .. }
        | ObjectiveRestoreCaptureError::InvalidLedger { .. }
        | ObjectiveRestoreCaptureError::ScoreMismatch
        | ObjectiveRestoreCaptureError::SnapshotMismatch => Outcome::ScoreMismatch,
        ObjectiveRestoreCaptureError::FingerprintMismatch => Outcome::FingerprintMismatch,
    }
}

impl From<super::LnsStateRestoreError> for ObjectiveRestoreCaptureError {
    fn from(error: super::LnsStateRestoreError) -> Self {
        match error {
            super::LnsStateRestoreError::Unsupported => Self::RestoreUnsupported,
            super::LnsStateRestoreError::Rejected => Self::RestoreRejected,
        }
    }
}

/// Primary exploration restore failure with optional compensation failure.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
#[error("exploration objective restore failed: {primary}; compensation failure: {compensation:?}")]
pub struct ExplorationObjectiveRestoreError {
    /// Requested-target verification failure.
    pub primary: ObjectiveRestoreCaptureError,
    /// Prior-pair verification failure after compensation, when any.
    pub compensation: Option<ObjectiveRestoreCaptureError>,
}

/// Primary archive restore failure with optional compensation failure.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
#[error("archive objective restore failed: {primary}; compensation failure: {compensation:?}")]
pub struct ArchiveObjectiveRestoreError {
    /// Requested-target verification failure.
    pub primary: ObjectiveRestoreCaptureError,
    /// Prior-pair verification failure after compensation, when any.
    pub compensation: Option<ObjectiveRestoreCaptureError>,
}

/// Primary terminal-best restore failure with optional compensation failure.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
#[error("terminal objective restore failed: {primary}; compensation failure: {compensation:?}")]
pub struct TerminalObjectiveRestoreError {
    /// Requested best-state verification failure.
    pub primary: ObjectiveRestoreCaptureError,
    /// Latest-accepted verification failure after compensation, when any.
    pub compensation: Option<ObjectiveRestoreCaptureError>,
}

impl ObjectiveObservationCaptureError {
    /// Preserves a complete typed evaluator defect, fatal at every capture seam.
    #[must_use]
    pub fn evaluation_failed_cause<C: evidence_schema::FailureCause + serde::Serialize>(
        cause: C,
    ) -> Self {
        Self::TypedEvaluationFailed(ObjectiveEvaluationFailure::from_cause(cause))
    }

    /// Declares an unmeasured trial refusal using the owning typed cause.
    ///
    /// A serialization failure is fatal, since recovery cannot discard the
    /// cause operands. Initial, selected and restored capture remain fatal even
    /// when this constructor produces a declared refusal.
    #[must_use]
    pub fn trial_refused<C: evidence_schema::FailureCause + serde::Serialize>(cause: C) -> Self {
        match DeclaredTrialRefusal::from_cause(cause) {
            Ok(refusal) => Self::TrialRefused { refusal },
            Err(failure) => Self::TypedEvaluationFailed(failure),
        }
    }

    /// Creates a domain evaluation failure.
    pub fn evaluation_failed(reason: impl Into<String>) -> Self {
        Self::EvaluationFailed {
            reason: reason.into(),
        }
    }
}

/// Produces one atomic score/snapshot pair from caller-owned domain state.
pub trait ObjectiveStateEvaluator<P: LnsProblem> {
    /// Evaluates the current state against the immutable validated run contract.
    fn evaluate(
        &mut self,
        problem: &P,
        contract: &ValidatedObjectiveObservationContract,
    ) -> Result<EvaluatedObjectiveState, ObjectiveObservationCaptureError>;
}
