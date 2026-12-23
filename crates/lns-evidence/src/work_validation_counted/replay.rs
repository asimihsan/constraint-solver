// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::{
    CountedPhaseOutcome, CountedPhaseReport, CountedReceiptView, CountedRemaining,
    CountedUnavailableCause, CountedWorkValidationError, PassCause, PhaseKind,
};

pub(super) fn phase_allowance(remaining: &CountedRemaining, phase: PhaseKind) -> u64 {
    match phase {
        PhaseKind::Selection => remaining.selection,
        PhaseKind::Realization => remaining.realization,
        PhaseKind::RepairConstruction => remaining.repair_construction,
        PhaseKind::Backend => remaining.backend,
        PhaseKind::Materialization => remaining.materialization,
        PhaseKind::Evaluation => remaining.evaluation,
        PhaseKind::Validation => remaining.validation,
    }
}

fn set_phase_allowance(remaining: &mut CountedRemaining, phase: PhaseKind, value: u64) {
    match phase {
        PhaseKind::Selection => remaining.selection = value,
        PhaseKind::Realization => remaining.realization = value,
        PhaseKind::RepairConstruction => remaining.repair_construction = value,
        PhaseKind::Backend => remaining.backend = value,
        PhaseKind::Materialization => remaining.materialization = value,
        PhaseKind::Evaluation => remaining.evaluation = value,
        PhaseKind::Validation => remaining.validation = value,
    }
}

pub(super) fn replay_receipt(
    remaining: &mut CountedRemaining,
    receipt: &dyn CountedReceiptView,
) -> Result<Option<PassCause>, CountedWorkValidationError> {
    let mut blocker = None;
    let mut first_stop = None;
    let mut failure = None;
    receipt.visit(&mut |phase, report| {
        if failure.is_some() {
            return;
        }
        match replay_report(remaining, &mut blocker, phase, report) {
            Ok(stop) if first_stop.is_none() => first_stop = stop,
            Ok(_) => {}
            Err(error) => failure = Some(error),
        }
    });
    failure.map_or(Ok(first_stop), Err)
}

pub(super) fn replay_report(
    remaining: &mut CountedRemaining,
    blocker: &mut Option<PhaseKind>,
    phase: PhaseKind,
    report: &dyn CountedPhaseReport,
) -> Result<Option<PassCause>, CountedWorkValidationError> {
    let allowance = phase_allowance(remaining, phase);
    if report.allowance() != allowance {
        return Err(CountedWorkValidationError::AllowanceMismatch {
            phase,
            expected: allowance,
            observed: report.allowance(),
        });
    }
    match report.outcome() {
        CountedPhaseOutcome::Executed { used, disposition } => {
            if used > allowance {
                return Err(CountedWorkValidationError::InvalidUsed {
                    phase,
                    allowance,
                    used,
                });
            }
            if let Some(existing) = blocker {
                return Err(CountedWorkValidationError::ExecutedAfterBlocker {
                    phase,
                    blocker: *existing,
                });
            }
            set_phase_allowance(remaining, phase, allowance - used);
            let stop = match disposition {
                crate::ExecutionDisposition::Completed => None,
                crate::ExecutionDisposition::Passed => Some(PassCause::PhasePassed),
                crate::ExecutionDisposition::Failed(()) => Some(PassCause::PhaseFailed),
            };
            if stop.is_some() {
                *blocker = Some(phase);
            }
            Ok(stop)
        }
        CountedPhaseOutcome::ExecutedUnavailable { used, .. } => {
            if used > allowance {
                return Err(CountedWorkValidationError::InvalidUsed {
                    phase,
                    allowance,
                    used,
                });
            }
            if let Some(existing) = blocker {
                return Err(CountedWorkValidationError::ExecutedAfterBlocker {
                    phase,
                    blocker: *existing,
                });
            }
            set_phase_allowance(remaining, phase, allowance - used);
            *blocker = Some(phase);
            Ok(Some(PassCause::PhaseUnavailable))
        }
        CountedPhaseOutcome::Unavailable(CountedUnavailableCause::AllowanceExhausted) => {
            if allowance != 0 {
                return Err(CountedWorkValidationError::FalseAllowanceExhaustion { phase });
            }
            if blocker.is_some() {
                return Err(CountedWorkValidationError::ExhaustedAllowanceHasOutcome { phase });
            }
            *blocker = Some(phase);
            Ok(Some(PassCause::PhaseUnavailable))
        }
        CountedPhaseOutcome::Unavailable(CountedUnavailableCause::BlockedBy(observed)) => {
            let Some(expected) = blocker else {
                return Err(CountedWorkValidationError::FirstPhaseBlocked { phase });
            };
            if *expected != observed {
                return Err(CountedWorkValidationError::WrongBlockedSuffix {
                    phase,
                    expected: *expected,
                    observed,
                });
            }
            Ok(None)
        }
        CountedPhaseOutcome::Unavailable(_) => {
            if let Some(existing) = blocker {
                return Err(CountedWorkValidationError::DirectCauseAfterBlocker {
                    phase,
                    blocker: *existing,
                });
            }
            *blocker = Some(phase);
            Ok(Some(PassCause::PhaseUnavailable))
        }
    }
}
