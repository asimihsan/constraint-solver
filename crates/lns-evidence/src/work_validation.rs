// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Stateful validation for projected phase-work evidence.
//!
//! The wire crate can order lifecycle boundaries, but it cannot infer the
//! meaning of a consumer's allowance, used-work, failure, or precondition
//! values.  [`WorkValidationPolicy`] is the explicit typed boundary for that
//! meaning.  A policy owns the remaining-allowance cursor and must validate
//! each complete seven-phase receipt, including the first direct blocker and
//! its blocked suffix.  This keeps LNS and domain semantics in their existing
//! authorities while making it explicit that checking only the final
//! allowance snapshot is insufficient.

use core::{any::Any, fmt::Debug};

use crate::{CountedWorkErrorEvidence, PhaseAccountingErrorEvidence, WorkAccountingErrorEvidence};
use crate::{
    ExecutionDisposition, PhaseKind, PhaseUnavailableCause, PhaseWorkEvidence, PhaseWorkOutcome,
    PhaseWorkVectorEvidence, TerminalEvidence, TransactionEvidence, ValidationError,
};

#[path = "work_validation/counted.rs"]
mod counted_types;
pub use counted_types::{
    CountedAccountingError, CountedPhaseOutcome, CountedRemaining, CountedUnavailableCause,
    CountedWorkCursor,
};

/// A typed stateful policy for one projected phase-work wire value.
///
/// The policy is called at all three lifecycle boundaries.  Its state should
/// contain the reconstructed remaining allowances (and any typed first-blocker
/// state needed by the policy).  Implementations reject allowance mismatches,
/// invalid used-work subtraction, false exhaustion, direct causes after a
/// blocker, and incorrect terminal snapshots.  The evidence crate deliberately
/// does not require a scalar counter, a string diagnostic, or an identity hash:
/// those would erase the consumer's phase vocabulary.
pub trait WorkValidationPolicy<A, C, S, Q, E, V, W, F, EV> {
    /// Stateful remaining-allowance cursor owned by the policy.
    type State;
    /// Exact typed policy error.
    type Error: Debug;

    /// Reconstructs the cursor from the run-start projection.
    fn start(&self, work: &W) -> Result<Self::State, Self::Error>;

    /// Validates one transaction projection and advances the cursor.
    fn transaction(
        &self,
        state: &mut Self::State,
        transaction: &TransactionEvidence<A, C, S, Q, E, V, W, F, EV>,
    ) -> Result<(), Self::Error>;

    /// Validates the terminal projection against the cursor left by the last
    /// transaction.
    fn terminal(
        &self,
        state: &Self::State,
        terminal: &TerminalEvidence<A, C, S, E, W>,
    ) -> Result<(), Self::Error>;
}

/// Typed failure from strict stateful work validation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkValidationError<E> {
    /// The ordinary readable record was structurally invalid.
    Structural(ValidationError),
    /// The run-start work could not initialize the policy cursor.
    Start(E),
    /// A transaction's work was inconsistent with its cursor.
    Transaction {
        /// Transaction position in the readable stream.
        transaction: u64,
        /// Exact policy-owned diagnostic.
        error: E,
    },
    /// The terminal work did not match the reconstructed cursor.
    Terminal(E),
}

/// Typed validation errors for the reusable counted seven-phase projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CountedWorkValidationError {
    /// A lifecycle boundary carried the wrong phase-work variant.
    WrongBoundary,
    /// A report repeated an allowance different from the replay cursor.
    AllowanceMismatch {
        /// Phase whose allowance differed.
        phase: PhaseKind,
        /// Cursor allowance.
        expected: u64,
        /// Reported allowance.
        observed: u64,
    },
    /// Used work exceeded its phase allowance.
    InvalidUsed {
        /// Phase whose subtraction failed.
        phase: PhaseKind,
        /// Cursor allowance.
        allowance: u64,
        /// Reported used work.
        used: u64,
    },
    /// A non-exhausted phase falsely claimed allowance exhaustion.
    FalseAllowanceExhaustion {
        /// Phase that falsely claimed exhaustion.
        phase: PhaseKind,
    },
    /// An exhausted phase reported an outcome other than exact exhaustion.
    ExhaustedAllowanceHasOutcome {
        /// Phase whose exhausted allowance had another outcome.
        phase: PhaseKind,
    },
    /// The first unavailable phase was already marked as blocked.
    FirstPhaseBlocked {
        /// Phase that incorrectly claimed an earlier blocker.
        phase: PhaseKind,
    },
    /// A blocked suffix named the wrong blocker.
    WrongBlockedSuffix {
        /// Phase in the malformed suffix.
        phase: PhaseKind,
        /// Authoritative first blocker.
        expected: PhaseKind,
        /// Reported blocker.
        observed: PhaseKind,
    },
    /// A later phase executed after a blocker.
    ExecutedAfterBlocker {
        /// Phase that incorrectly executed.
        phase: PhaseKind,
        /// Authoritative first blocker.
        blocker: PhaseKind,
    },
    /// A later phase reported a direct cause after a blocker.
    DirectCauseAfterBlocker {
        /// Phase with the malformed direct cause.
        phase: PhaseKind,
        /// Authoritative first blocker.
        blocker: PhaseKind,
    },
    /// The transaction boundary did not equal replayed remaining work.
    RemainingMismatch {
        /// Replayed remaining vector.
        expected: CountedRemaining,
        /// Reported remaining vector.
        observed: CountedRemaining,
    },
    /// A stopped terminal did not repeat its transaction receipt exactly.
    TerminalReceiptMismatch,
    /// A charged transaction omitted its phase receipt.
    TransactionReceiptMissing,
    /// A transaction carried an impossible receipt/terminal combination.
    TransactionReceiptMismatch,
    /// A charged pass disagreed with the first stopping receipt condition.
    TransactionPassCauseMismatch {
        /// Cause reconstructed from the first stopping receipt condition.
        expected: crate::PassCause,
        /// Cause retained by the transaction outcome.
        observed: crate::PassCause,
    },
    /// A charged pass receipt contained no stopping condition.
    TransactionPassWithoutStoppingReceipt {
        /// Cause retained by the transaction outcome.
        observed: crate::PassCause,
    },
    /// A decided transaction retained a receipt that stopped a phase suffix.
    DecidedTransactionHasStoppingReceipt {
        /// Stop reconstructed from the first stopping receipt condition.
        observed: crate::PassCause,
    },
    /// A terminal transaction did not carry the required terminal authority.
    TransactionTerminalMismatch,
    /// Terminal initial allowances differed from run-start allowances.
    TerminalBudgetMismatch,
    /// An accounting rejection did not contain a failing report.
    AccountingRejectionNotInvalid {
        /// Report named as invalid but accepted by replay.
        phase: PhaseKind,
    },
    /// The terminal accounting rejection disagreed with its last-valid cursor.
    AccountingRejectionRemainingMismatch,
    /// The retained accounting error did not identify the replayed failure.
    AccountingRejectionErrorMismatch {
        /// Error reconstructed from the invalid report.
        expected: CountedAccountingError,
        /// Error retained by the accounting rejection.
        observed: CountedAccountingError,
    },
    /// The retained accounting error changed an exact report operand.
    AccountingRejectionErrorOperandsMismatch {
        /// Phase whose retained report operands differed.
        phase: PhaseKind,
    },
}

type CountedReport<F, C> = PhaseWorkEvidence<u64, u64, F, C>;
type CountedReceipt<F1, F2, F3, F4, F5, F6, F7, C1, C2, C3, C4, C5, C6, C7> =
    PhaseWorkVectorEvidence<
        CountedReport<F1, C1>,
        CountedReport<F2, C2>,
        CountedReport<F3, C3>,
        CountedReport<F4, C4>,
        CountedReport<F5, C5>,
        CountedReport<F6, C6>,
        CountedReport<F7, C7>,
    >;

/// A counted projected phase report without erasing its original wire value.
pub trait CountedPhaseReport {
    /// Returns the repeated allowance.
    fn allowance(&self) -> u64;
    /// Returns the counted outcome classification.
    fn outcome(&self) -> CountedPhaseOutcome;
    /// Compares the complete typed wire outcome, including failure and
    /// precondition operands, without erasing them from the wire contract.
    fn exact_outcome_matches(&self, outcome: &dyn Any) -> bool;
}

/// Exact accounting-error view for one counted phase.
pub trait CountedPhaseAccountingErrorView {
    /// Returns the normalized numeric accounting facts.
    fn normalized(&self, phase: PhaseKind) -> CountedAccountingError;
    /// Compares every retained report operand and cause with the report that
    /// replay identified as invalid.
    fn matches_report(&self, expected: u64, report: &dyn CountedPhaseReport) -> bool;
}

/// Exact accounting-error view for the heterogeneous seven-phase error.
pub trait CountedAccountingErrorView {
    /// Returns the normalized error for the named phase.
    fn normalized(&self, phase: PhaseKind) -> CountedAccountingError;
    /// Compares the selected phase's exact error operands with its report.
    fn matches_report(
        &self,
        phase: PhaseKind,
        expected: u64,
        report: &dyn CountedPhaseReport,
    ) -> bool;
}

impl<F, C> CountedPhaseReport for CountedReport<F, C>
where
    F: 'static + Eq,
    C: 'static + Eq,
{
    fn allowance(&self) -> u64 {
        self.allowance
    }

    fn outcome(&self) -> CountedPhaseOutcome {
        match &self.outcome {
            PhaseWorkOutcome::Executed { used, disposition } => CountedPhaseOutcome::Executed {
                used: *used,
                disposition: match disposition {
                    ExecutionDisposition::Completed => ExecutionDisposition::Completed,
                    ExecutionDisposition::Passed => ExecutionDisposition::Passed,
                    ExecutionDisposition::Failed(_) => ExecutionDisposition::Failed(()),
                },
            },
            PhaseWorkOutcome::ExecutedUnavailable { used, cause } => {
                CountedPhaseOutcome::ExecutedUnavailable {
                    used: *used,
                    cause: counted_unavailable(cause),
                }
            }
            PhaseWorkOutcome::Unavailable(cause) => {
                CountedPhaseOutcome::Unavailable(counted_unavailable(cause))
            }
        }
    }

    fn exact_outcome_matches(&self, outcome: &dyn Any) -> bool {
        outcome.downcast_ref::<PhaseWorkOutcome<u64, F, C>>() == Some(&self.outcome)
    }
}

fn counted_unavailable<C>(cause: &PhaseUnavailableCause<C>) -> CountedUnavailableCause {
    match cause {
        PhaseUnavailableCause::AllowanceExhausted => CountedUnavailableCause::AllowanceExhausted,
        PhaseUnavailableCause::PreconditionFailed(_) => CountedUnavailableCause::PreconditionFailed,
        PhaseUnavailableCause::ProtocolRejected(protocol_cause) => {
            CountedUnavailableCause::ProtocolRejected(*protocol_cause)
        }
        PhaseUnavailableCause::BlockedBy(phase) => CountedUnavailableCause::BlockedBy(*phase),
    }
}

impl<F, P> CountedPhaseAccountingErrorView
    for PhaseAccountingErrorEvidence<u64, u64, F, P, CountedWorkErrorEvidence>
where
    F: 'static + Eq,
    P: 'static + Eq,
{
    fn normalized(&self, phase: PhaseKind) -> CountedAccountingError {
        match self {
            Self::AllowanceMismatch { expected, reported } => {
                CountedAccountingError::AllowanceMismatch {
                    phase,
                    expected: *expected,
                    reported: *reported,
                }
            }
            Self::InvalidUsed {
                allowance,
                used,
                cause,
            } => CountedAccountingError::InvalidUsed {
                phase,
                allowance: *allowance,
                used: *used,
                cause: *cause,
            },
            Self::FalseAllowanceExhaustion { remaining, .. } => {
                CountedAccountingError::FalseAllowanceExhaustion {
                    phase,
                    remaining: *remaining,
                }
            }
            Self::ExhaustedAllowanceHasOutcome { remaining, .. } => {
                CountedAccountingError::ExhaustedAllowanceHasOutcome {
                    phase,
                    remaining: *remaining,
                }
            }
        }
    }

    fn matches_report(&self, expected: u64, report: &dyn CountedPhaseReport) -> bool {
        match self {
            Self::AllowanceMismatch {
                expected: actual, ..
            } => *actual == expected && report.allowance() != expected,
            Self::InvalidUsed {
                allowance,
                used,
                cause,
            } => {
                *allowance == expected
                    && cause.allowance == *allowance
                    && cause.used == *used
                    && matches!(
                        report.outcome(),
                        CountedPhaseOutcome::Executed {
                            used: observed,
                            ..
                        }
                        | CountedPhaseOutcome::ExecutedUnavailable {
                            used: observed,
                            ..
                        } if observed == *used
                    )
            }
            Self::FalseAllowanceExhaustion {
                remaining,
                reported,
            }
            | Self::ExhaustedAllowanceHasOutcome {
                remaining,
                reported,
            } => *remaining == expected && report.exact_outcome_matches(reported),
        }
    }
}

impl<S, R, C, B, M, E, V> CountedAccountingErrorView
    for WorkAccountingErrorEvidence<S, R, C, B, M, E, V>
where
    S: CountedPhaseAccountingErrorView,
    R: CountedPhaseAccountingErrorView,
    C: CountedPhaseAccountingErrorView,
    B: CountedPhaseAccountingErrorView,
    M: CountedPhaseAccountingErrorView,
    E: CountedPhaseAccountingErrorView,
    V: CountedPhaseAccountingErrorView,
{
    fn normalized(&self, phase: PhaseKind) -> CountedAccountingError {
        match (phase, self) {
            (PhaseKind::Selection, Self::Selection(error)) => error.normalized(phase),
            (PhaseKind::Realization, Self::Realization(error)) => error.normalized(phase),
            (PhaseKind::RepairConstruction, Self::RepairConstruction(error)) => {
                error.normalized(phase)
            }
            (PhaseKind::Backend, Self::Backend(error)) => error.normalized(phase),
            (PhaseKind::Materialization, Self::Materialization(error)) => error.normalized(phase),
            (PhaseKind::Evaluation, Self::Evaluation(error)) => error.normalized(phase),
            (PhaseKind::Validation, Self::Validation(error)) => error.normalized(phase),
            _ => CountedAccountingError::WrongPhase { phase },
        }
    }

    fn matches_report(
        &self,
        phase: PhaseKind,
        expected: u64,
        report: &dyn CountedPhaseReport,
    ) -> bool {
        match (phase, self) {
            (PhaseKind::Selection, Self::Selection(error)) => {
                error.matches_report(expected, report)
            }
            (PhaseKind::Realization, Self::Realization(error)) => {
                error.matches_report(expected, report)
            }
            (PhaseKind::RepairConstruction, Self::RepairConstruction(error)) => {
                error.matches_report(expected, report)
            }
            (PhaseKind::Backend, Self::Backend(error)) => error.matches_report(expected, report),
            (PhaseKind::Materialization, Self::Materialization(error)) => {
                error.matches_report(expected, report)
            }
            (PhaseKind::Evaluation, Self::Evaluation(error)) => {
                error.matches_report(expected, report)
            }
            (PhaseKind::Validation, Self::Validation(error)) => {
                error.matches_report(expected, report)
            }
            _ => false,
        }
    }
}

#[path = "work_validation_views.rs"]
mod views;
pub use views::{CountedAccountingRejectionView, CountedReceiptView};

#[path = "work_validation_counted.rs"]
mod counted;

pub use counted::{CountedTerminalView, CountedWorkValidationPolicy};
