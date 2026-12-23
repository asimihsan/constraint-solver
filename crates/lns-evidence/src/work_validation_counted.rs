// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Replay policy for the standard counted seven-phase projection.

use crate::{
    ExactProposalTerminalEvidence, LifecyclePhaseEvidence, PassCause, PhaseKind,
    ProposalEvidenceValidation, RunWorkEvidence, TerminalEvidence, TerminalWorkEvidence,
    TransactionEvidence, TransactionWorkEvidence,
};

use super::{
    CountedAccountingRejectionView, CountedPhaseOutcome, CountedPhaseReport, CountedReceiptView,
    CountedRemaining, CountedUnavailableCause, CountedWorkCursor, CountedWorkValidationError,
    WorkValidationPolicy,
};

#[path = "work_validation_counted/rejection.rs"]
mod rejection;
use rejection::replay_rejection;
#[path = "work_validation_counted/replay.rs"]
mod replay;
use replay::{phase_allowance, replay_receipt, replay_report};

/// The terminal projection view consumed by [`CountedWorkValidationPolicy`].
pub trait CountedTerminalView<Receipt> {
    /// Remaining allowances at the terminal boundary.
    fn remaining(&self) -> &CountedRemaining;
    /// Receipt retained by a normal stopped terminal, if any.
    fn stopped_receipt(&self) -> Option<&Receipt>;
    /// Lossless accounting rejection, if this was an accounting stop.
    fn accounting_rejection(&self) -> Option<&dyn CountedAccountingRejectionView>;
    /// Validates the lossless proposal progress and its retained causes.
    fn proposal_is_valid(&self) -> bool;
    /// Exact transaction outcome required by this terminal authority.
    fn expected_exhaustion(&self) -> Option<CountedTerminalExhaustion>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CountedTerminalExhaustion {
    Accounting,
    Protocol(crate::ProtocolRejection),
}

impl<Progress, Receipt, Rejection, Composition, Operator> CountedTerminalView<Receipt>
    for ExactProposalTerminalEvidence<
        Progress,
        Receipt,
        Rejection,
        CountedRemaining,
        Composition,
        Operator,
    >
where
    Progress: ProposalEvidenceValidation,
    Receipt: CountedReceiptView,
    Rejection: CountedAccountingRejectionView,
{
    fn remaining(&self) -> &CountedRemaining {
        match self {
            Self::AccountingRejected { rejection, .. } => rejection.remaining(),
            Self::Stopped { remaining, .. }
            | Self::SelectionCompositionRejected { remaining, .. }
            | Self::OperatorSelectionRejected { remaining, .. } => remaining,
            Self::OperatorSelectionAccountingRejected { accounting, .. } => accounting.remaining(),
        }
    }

    fn stopped_receipt(&self) -> Option<&Receipt> {
        match self {
            Self::Stopped { receipt, .. }
            | Self::SelectionCompositionRejected { receipt, .. }
            | Self::OperatorSelectionRejected { receipt, .. } => Some(receipt),
            Self::AccountingRejected { .. } | Self::OperatorSelectionAccountingRejected { .. } => {
                None
            }
        }
    }

    fn accounting_rejection(&self) -> Option<&dyn CountedAccountingRejectionView> {
        match self {
            Self::Stopped { .. } => None,
            Self::AccountingRejected { rejection, .. } => Some(rejection),
            Self::OperatorSelectionAccountingRejected { accounting, .. } => Some(accounting),
            Self::SelectionCompositionRejected { .. } | Self::OperatorSelectionRejected { .. } => {
                None
            }
        }
    }

    fn proposal_is_valid(&self) -> bool {
        self.validate_proposal().is_ok()
            && match self {
                Self::Stopped { .. } | Self::AccountingRejected { .. } => true,
                Self::SelectionCompositionRejected { receipt, .. } => {
                    selection_outcome_matches(receipt, false)
                }
                Self::OperatorSelectionRejected { receipt, .. } => {
                    selection_outcome_matches(receipt, true)
                }
                Self::OperatorSelectionAccountingRejected { accounting, .. } => {
                    accounting.invalid_protocol_rejection().is_some()
                }
            }
    }

    fn expected_exhaustion(&self) -> Option<CountedTerminalExhaustion> {
        match self {
            Self::Stopped { .. } => None,
            Self::AccountingRejected { rejection, .. } => {
                Some(rejection.invalid_protocol_rejection().map_or(
                    CountedTerminalExhaustion::Accounting,
                    CountedTerminalExhaustion::Protocol,
                ))
            }
            Self::SelectionCompositionRejected { .. } => Some(CountedTerminalExhaustion::Protocol(
                crate::ProtocolRejection::InvalidSelectionComposition,
            )),
            Self::OperatorSelectionRejected { .. }
            | Self::OperatorSelectionAccountingRejected { .. } => {
                Some(CountedTerminalExhaustion::Protocol(
                    crate::ProtocolRejection::InvalidOperatorCapability,
                ))
            }
        }
    }
}

fn selection_outcome_matches(receipt: &dyn CountedReceiptView, executed: bool) -> bool {
    let mut matches = false;
    receipt.visit(&mut |phase, report| {
        if phase == PhaseKind::Selection {
            matches = match report.outcome() {
                CountedPhaseOutcome::ExecutedUnavailable {
                    cause: CountedUnavailableCause::ProtocolRejected(_),
                    ..
                } => executed,
                CountedPhaseOutcome::Unavailable(CountedUnavailableCause::ProtocolRejected(_)) => {
                    !executed
                }
                CountedPhaseOutcome::Executed { .. }
                | CountedPhaseOutcome::ExecutedUnavailable { .. }
                | CountedPhaseOutcome::Unavailable(_) => false,
            };
        }
    });
    matches
}

type CountedLifecycle<Setup, Receipt, Progress, Rejection, Composition, Operator> =
    LifecyclePhaseEvidence<
        RunWorkEvidence<Setup, CountedRemaining>,
        TransactionWorkEvidence<
            Receipt,
            ExactProposalTerminalEvidence<
                Progress,
                Receipt,
                Rejection,
                CountedRemaining,
                Composition,
                Operator,
            >,
            CountedRemaining,
        >,
        TerminalWorkEvidence<CountedRemaining>,
    >;

/// Stateful validation policy for the standard counted seven-phase wire.
///
/// This policy is deliberately limited to the generic counted projection:
/// domain failure and precondition values remain in the receipt, while this
/// policy checks the common allowance, subtraction, blocker, suffix, and
/// terminal invariants around them.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CountedWorkValidationPolicy;

impl<
    Action,
    Candidate,
    State,
    Quality,
    RealizationError,
    FinalValidationError,
    Setup,
    Receipt,
    Progress,
    Rejection,
    Composition,
    Operator,
    Facts,
    Evaluation,
>
    WorkValidationPolicy<
        Action,
        Candidate,
        State,
        Quality,
        RealizationError,
        FinalValidationError,
        CountedLifecycle<Setup, Receipt, Progress, Rejection, Composition, Operator>,
        Facts,
        Evaluation,
    > for CountedWorkValidationPolicy
where
    Progress: ProposalEvidenceValidation,
    Receipt: CountedReceiptView + Clone + Eq,
    Rejection: CountedAccountingRejectionView,
{
    type State = CountedWorkCursor;
    type Error = CountedWorkValidationError;

    fn start(
        &self,
        work: &CountedLifecycle<Setup, Receipt, Progress, Rejection, Composition, Operator>,
    ) -> Result<Self::State, Self::Error> {
        let LifecyclePhaseEvidence::Start(RunWorkEvidence { phase_budget, .. }) = work else {
            return Err(CountedWorkValidationError::WrongBoundary);
        };
        Ok(CountedWorkCursor {
            budget: phase_budget.clone(),
            remaining: phase_budget.clone(),
        })
    }

    fn transaction(
        &self,
        state: &mut Self::State,
        transaction: &TransactionEvidence<
            Action,
            Candidate,
            State,
            Quality,
            RealizationError,
            FinalValidationError,
            CountedLifecycle<Setup, Receipt, Progress, Rejection, Composition, Operator>,
            Facts,
            Evaluation,
        >,
    ) -> Result<(), Self::Error> {
        let LifecyclePhaseEvidence::Transaction(TransactionWorkEvidence {
            receipt,
            terminal,
            remaining,
        }) = &transaction.phase_work
        else {
            return Err(CountedWorkValidationError::WrongBoundary);
        };
        let before = state.remaining.clone();
        if terminal
            .as_ref()
            .is_some_and(|terminal_value| !terminal_value.proposal_is_valid())
        {
            return Err(CountedWorkValidationError::TerminalReceiptMismatch);
        }
        match &transaction.outcome {
            crate::TransactionOutcome::Decided { .. } => {
                if receipt.is_none() || terminal.is_some() {
                    return Err(CountedWorkValidationError::TransactionReceiptMismatch);
                }
            }
            crate::TransactionOutcome::Passed { .. } => {
                let Some(receipt_value) = receipt else {
                    return Err(CountedWorkValidationError::TransactionReceiptMissing);
                };
                if terminal.as_ref().is_some_and(|terminal_value| {
                    terminal_value.accounting_rejection().is_some()
                        || terminal_value.expected_exhaustion().is_some()
                        || terminal_value.stopped_receipt() != Some(receipt_value)
                }) {
                    return Err(CountedWorkValidationError::TransactionTerminalMismatch);
                }
            }
            crate::TransactionOutcome::Exhausted { .. } => {
                let Some(terminal_value) = terminal else {
                    return Err(CountedWorkValidationError::TransactionTerminalMismatch);
                };
                let receipt_matches = if terminal_value.accounting_rejection().is_some() {
                    receipt.is_none()
                } else {
                    terminal_value.stopped_receipt() == receipt.as_ref()
                };
                if !receipt_matches {
                    return Err(CountedWorkValidationError::TransactionTerminalMismatch);
                }
                if !terminal_exhaustion_matches(
                    terminal_value.expected_exhaustion(),
                    &transaction.outcome,
                ) {
                    return Err(CountedWorkValidationError::TransactionTerminalMismatch);
                }
            }
        }
        if let Some(terminal_value) = terminal {
            if let Some(rejection) = terminal_value.accounting_rejection() {
                if receipt.is_some() {
                    return Err(CountedWorkValidationError::TerminalReceiptMismatch);
                }
                let mut expected = before;
                replay_rejection(&mut expected, rejection)?;
                if expected != *remaining || rejection.remaining() != remaining {
                    return Err(CountedWorkValidationError::AccountingRejectionRemainingMismatch);
                }
                state.remaining = expected;
                return Ok(());
            }
            let Some(stopped_receipt) = terminal_value.stopped_receipt() else {
                return Err(CountedWorkValidationError::TerminalReceiptMismatch);
            };
            if receipt.as_ref() != Some(stopped_receipt) {
                return Err(CountedWorkValidationError::TerminalReceiptMismatch);
            }
        }
        if let Some(receipt_value) = receipt {
            let first_stop = replay_receipt(&mut state.remaining, receipt_value)?;
            validate_replayed_outcome(&transaction.outcome, first_stop)?;
        }
        if state.remaining != *remaining {
            return Err(CountedWorkValidationError::RemainingMismatch {
                expected: state.remaining.clone(),
                observed: remaining.clone(),
            });
        }
        Ok(())
    }

    fn terminal(
        &self,
        state: &Self::State,
        terminal: &TerminalEvidence<
            Action,
            Candidate,
            State,
            RealizationError,
            CountedLifecycle<Setup, Receipt, Progress, Rejection, Composition, Operator>,
        >,
    ) -> Result<(), Self::Error> {
        let LifecyclePhaseEvidence::Terminal(TerminalWorkEvidence {
            phase_budget,
            phase_remaining,
        }) = &terminal.phase_work
        else {
            return Err(CountedWorkValidationError::WrongBoundary);
        };
        if *phase_budget != state.budget {
            return Err(CountedWorkValidationError::TerminalBudgetMismatch);
        }
        if *phase_remaining != state.remaining {
            return Err(CountedWorkValidationError::RemainingMismatch {
                expected: state.remaining.clone(),
                observed: phase_remaining.clone(),
            });
        }
        Ok(())
    }
}

fn terminal_exhaustion_matches<A, C, S, Q, E, V, F, EV>(
    expected: Option<CountedTerminalExhaustion>,
    outcome: &crate::TransactionOutcome<A, C, S, Q, E, V, F, EV>,
) -> bool {
    match (expected, outcome) {
        (
            Some(CountedTerminalExhaustion::Accounting),
            crate::TransactionOutcome::Exhausted {
                cause: crate::ExhaustionCause::PhaseWorkAccountingRejected,
            },
        )
        | (None, crate::TransactionOutcome::Exhausted { .. }) => true,
        (
            Some(CountedTerminalExhaustion::Protocol(expected_protocol)),
            crate::TransactionOutcome::Exhausted {
                cause: crate::ExhaustionCause::ProtocolRejected(observed),
            },
        ) => expected_protocol == *observed,
        _ => false,
    }
}

fn validate_replayed_outcome<
    Action,
    Candidate,
    State,
    Quality,
    Error,
    Validation,
    Facts,
    Evaluation,
>(
    outcome: &crate::TransactionOutcome<
        Action,
        Candidate,
        State,
        Quality,
        Error,
        Validation,
        Facts,
        Evaluation,
    >,
    first_stop: Option<PassCause>,
) -> Result<(), CountedWorkValidationError> {
    match (outcome, first_stop) {
        (crate::TransactionOutcome::Decided { .. }, Some(observed)) => {
            Err(CountedWorkValidationError::DecidedTransactionHasStoppingReceipt { observed })
        }
        (crate::TransactionOutcome::Passed { cause, .. }, Some(expected)) if expected != *cause => {
            Err(CountedWorkValidationError::TransactionPassCauseMismatch {
                expected,
                observed: *cause,
            })
        }
        (crate::TransactionOutcome::Passed { cause, .. }, None) => Err(
            CountedWorkValidationError::TransactionPassWithoutStoppingReceipt { observed: *cause },
        ),
        (crate::TransactionOutcome::Decided { .. }, None)
        | (crate::TransactionOutcome::Passed { .. }, Some(_))
        | (crate::TransactionOutcome::Exhausted { .. }, _) => Ok(()),
    }
}
