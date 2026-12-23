// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact accounting-rejection replay for the counted policy.

use crate::{CountedWorkErrorEvidence, PhaseKind};

use super::{phase_allowance, replay_report};
use crate::work_validation::{
    CountedAccountingError, CountedAccountingRejectionView, CountedRemaining,
    CountedWorkValidationError,
};

pub(super) fn replay_rejection(
    remaining: &mut CountedRemaining,
    rejection: &dyn CountedAccountingRejectionView,
) -> Result<(), CountedWorkValidationError> {
    let invalid_phase = rejection.invalid_phase();
    let mut invalid_seen = false;
    let mut failure = None;
    let mut blocker = None;
    rejection.visit(&mut |phase, report| {
        if failure.is_some() || invalid_seen {
            return;
        }
        if phase == invalid_phase {
            let before = remaining.clone();
            let before_blocker = blocker;
            if let Err(error) = replay_report(remaining, &mut blocker, phase, report) {
                let expected_error = replayed_accounting_error(phase, &before, &error);
                let before_allowance = phase_allowance(&before, phase);
                *remaining = before;
                blocker = before_blocker;
                let Some(expected) = expected_error else {
                    failure = Some(error);
                    return;
                };
                let observed = rejection.accounting_error().normalized(phase);
                if observed != expected {
                    failure = Some(
                        CountedWorkValidationError::AccountingRejectionErrorMismatch {
                            expected,
                            observed,
                        },
                    );
                    return;
                }
                if !rejection
                    .accounting_error()
                    .matches_report(phase, before_allowance, report)
                {
                    failure = Some(
                        CountedWorkValidationError::AccountingRejectionErrorOperandsMismatch {
                            phase,
                        },
                    );
                    return;
                }
                invalid_seen = true;
            } else {
                *remaining = before;
                blocker = before_blocker;
                failure = Some(CountedWorkValidationError::AccountingRejectionNotInvalid { phase });
            }
        } else {
            let result = replay_report(remaining, &mut blocker, phase, report);
            if result.is_err() {
                failure = result.err();
            }
        }
    });
    if let Some(error) = failure {
        return Err(error);
    }
    if !invalid_seen {
        return Err(CountedWorkValidationError::AccountingRejectionNotInvalid {
            phase: invalid_phase,
        });
    }
    if rejection.remaining() != remaining {
        return Err(CountedWorkValidationError::AccountingRejectionRemainingMismatch);
    }
    Ok(())
}

fn replayed_accounting_error(
    phase: PhaseKind,
    before: &CountedRemaining,
    error: &CountedWorkValidationError,
) -> Option<CountedAccountingError> {
    match error {
        CountedWorkValidationError::AllowanceMismatch {
            expected, observed, ..
        } => Some(CountedAccountingError::AllowanceMismatch {
            phase,
            expected: *expected,
            reported: *observed,
        }),
        CountedWorkValidationError::InvalidUsed {
            phase: error_phase,
            allowance,
            used,
        } if *error_phase == phase => Some(CountedAccountingError::InvalidUsed {
            phase,
            allowance: *allowance,
            used: *used,
            cause: CountedWorkErrorEvidence {
                allowance: *allowance,
                used: *used,
            },
        }),
        CountedWorkValidationError::FalseAllowanceExhaustion { phase: error_phase }
            if *error_phase == phase =>
        {
            Some(CountedAccountingError::FalseAllowanceExhaustion {
                phase,
                remaining: phase_allowance(before, phase),
            })
        }
        CountedWorkValidationError::ExhaustedAllowanceHasOutcome { phase: error_phase }
            if *error_phase == phase =>
        {
            Some(CountedAccountingError::ExhaustedAllowanceHasOutcome {
                phase,
                remaining: phase_allowance(before, phase),
            })
        }
        CountedWorkValidationError::WrongBoundary
        | CountedWorkValidationError::InvalidUsed { .. }
        | CountedWorkValidationError::FalseAllowanceExhaustion { .. }
        | CountedWorkValidationError::ExhaustedAllowanceHasOutcome { .. }
        | CountedWorkValidationError::FirstPhaseBlocked { .. }
        | CountedWorkValidationError::WrongBlockedSuffix { .. }
        | CountedWorkValidationError::ExecutedAfterBlocker { .. }
        | CountedWorkValidationError::DirectCauseAfterBlocker { .. }
        | CountedWorkValidationError::RemainingMismatch { .. }
        | CountedWorkValidationError::TerminalReceiptMismatch
        | CountedWorkValidationError::TransactionReceiptMissing
        | CountedWorkValidationError::TransactionReceiptMismatch
        | CountedWorkValidationError::TransactionPassCauseMismatch { .. }
        | CountedWorkValidationError::TransactionPassWithoutStoppingReceipt { .. }
        | CountedWorkValidationError::DecidedTransactionHasStoppingReceipt { .. }
        | CountedWorkValidationError::TransactionTerminalMismatch
        | CountedWorkValidationError::TerminalBudgetMismatch
        | CountedWorkValidationError::AccountingRejectionNotInvalid { .. }
        | CountedWorkValidationError::AccountingRejectionRemainingMismatch
        | CountedWorkValidationError::AccountingRejectionErrorMismatch { .. }
        | CountedWorkValidationError::AccountingRejectionErrorOperandsMismatch { .. } => None,
    }
}
