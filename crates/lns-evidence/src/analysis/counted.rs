// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Classification adapter for the standard counted seven-phase projection.

use super::{PhaseAnalysis, RunAnalysis, WorkReplayed};
use crate::{
    CountedPhaseOutcome, CountedReceiptView, CountedTerminalView as _, CountedUnavailableCause,
    CountedWorkValidationError, CountedWorkValidationPolicy, EvaluationEvidence,
    ExactProposalTerminalEvidence, LifecyclePhaseEvidence, ProposalEvidenceValidation,
    RunEvidenceV2, RunWorkEvidence, TerminalWorkEvidence, TransactionWorkEvidence,
    WorkValidationError,
};

/// Standard seven-phase lifecycle projection using counted allowances.
pub type CountedRunWork<Setup, Receipt, Progress, Rejection, Composition, Operator> =
    LifecyclePhaseEvidence<
        RunWorkEvidence<Setup, crate::CountedRemaining>,
        TransactionWorkEvidence<
            Receipt,
            ExactProposalTerminalEvidence<
                Progress,
                Receipt,
                Rejection,
                crate::CountedRemaining,
                Composition,
                Operator,
            >,
            crate::CountedRemaining,
        >,
        TerminalWorkEvidence<crate::CountedRemaining>,
    >;

/// Typed analysis of one counted accounting rejection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccountingRejectionAnalysis {
    /// Phase whose report could not be accounted for.
    pub invalid_phase: crate::PhaseKind,
    /// Classified reports accepted before the invalid report.
    pub accepted_prefix: Vec<super::PhaseOutcomeClass>,
    /// Classification of the distinct invalid report.
    pub invalid_report: super::PhaseOutcomeClass,
    /// Exact normalized accounting error retained by the rejection authority.
    pub error: crate::CountedAccountingError,
}

/// Analyze the standard counted seven-phase projection and classify every
/// retained report.
#[expect(
    clippy::result_large_err,
    clippy::type_complexity,
    reason = "The counted adapter preserves the existing typed work validation error."
)]
pub fn analyze_counted_run_with_work<
    Configuration,
    Inventory,
    A,
    C,
    S,
    Q,
    E,
    V,
    F,
    EV,
    Setup,
    Receipt,
    Progress,
    Rejection,
    Composition,
    Operator,
>(
    evidence: &RunEvidenceV2<
        Configuration,
        Inventory,
        A,
        C,
        S,
        Q,
        E,
        CountedRunWork<Setup, Receipt, Progress, Rejection, Composition, Operator>,
        V,
        F,
        EV,
    >,
) -> Result<RunAnalysis<A, C, S, E, WorkReplayed>, WorkValidationError<CountedWorkValidationError>>
where
    A: Clone + Eq,
    C: Clone + Eq,
    S: Clone + Eq,
    Q: Copy + Ord + Eq,
    E: Clone + Eq,
    V: Eq,
    F: Eq + ProposalEvidenceValidation,
    EV: Eq + EvaluationEvidence<Q>,
    Setup: Clone + Eq,
    Progress: ProposalEvidenceValidation + Clone + Eq,
    Receipt: CountedReceiptView + Clone + Eq,
    Rejection: crate::CountedAccountingRejectionView + Clone + Eq,
    Composition: Clone + Eq,
    Operator: Clone + Eq,
{
    let mut analysis = super::analyze_run_with_work(evidence, &CountedWorkValidationPolicy)?;
    let LifecyclePhaseEvidence::Start(RunWorkEvidence { phase_budget, .. }) =
        evidence.start().phase_work.clone()
    else {
        return Err(WorkValidationError::Transaction {
            transaction: 0,
            error: CountedWorkValidationError::WrongBoundary,
        });
    };
    let transaction_boundaries = evidence
        .transactions()
        .iter()
        .map(|transaction| {
            let LifecyclePhaseEvidence::Transaction(TransactionWorkEvidence { remaining, .. }) =
                &transaction.phase_work
            else {
                return None;
            };
            Some(remaining.clone())
        })
        .collect::<Option<Vec<_>>>()
        .ok_or(WorkValidationError::Transaction {
            transaction: 0,
            error: CountedWorkValidationError::WrongBoundary,
        })?;
    let LifecyclePhaseEvidence::Terminal(TerminalWorkEvidence {
        phase_remaining, ..
    }) = evidence.terminal().phase_work.clone()
    else {
        return Err(WorkValidationError::Terminal(
            CountedWorkValidationError::WrongBoundary,
        ));
    };
    analysis.work =
        super::WorkSnapshots::counted(phase_budget, transaction_boundaries, phase_remaining);
    analysis.phases.available = true;
    for transaction in evidence.transactions() {
        if let crate::TransactionOutcome::Exhausted {
            cause: crate::ExhaustionCause::ProtocolRejected(_),
        } = &transaction.outcome
        {
            analysis.phases.protocol_rejections =
                analysis.phases.protocol_rejections.saturating_add(1);
        }
        let LifecyclePhaseEvidence::Transaction(TransactionWorkEvidence {
            receipt: receipt_value,
            terminal: terminal_boundary,
            ..
        }) = &transaction.phase_work
        else {
            continue;
        };
        if let Some(receipt) = receipt_value {
            classify_receipt(&mut analysis.phases, receipt);
        }
        if let Some(terminal_value) = terminal_boundary
            && let Some(rejection) = terminal_value.accounting_rejection()
        {
            analysis.phases.accounting_rejections =
                analysis.phases.accounting_rejections.saturating_add(1);
            let invalid_phase = rejection.invalid_phase();
            let mut accepted_prefix = Vec::new();
            let mut invalid_report = None;
            rejection.visit(&mut |phase, report| {
                let class = if phase == invalid_phase {
                    phase_outcome_class(report)
                } else {
                    classify_report_at(&mut analysis.phases, phase, report)
                };
                if phase == invalid_phase {
                    invalid_report = Some(class);
                } else {
                    accepted_prefix.push(class);
                }
            });
            if let Some(invalid_class) = invalid_report {
                analysis
                    .phases
                    .accounting_rejection_details
                    .push(AccountingRejectionAnalysis {
                        invalid_phase,
                        accepted_prefix,
                        invalid_report: invalid_class,
                        error: rejection.accounting_error().normalized(invalid_phase),
                    });
            }
        }
    }
    Ok(analysis)
}

fn classify_report_at(
    analysis: &mut PhaseAnalysis,
    phase: crate::PhaseKind,
    report: &dyn crate::CountedPhaseReport,
) -> super::PhaseOutcomeClass {
    let index = phase_index(phase);
    let outcome = report.outcome();
    let counts = &mut analysis.phases[index];
    counts.reports = counts.reports.saturating_add(1);
    let class = phase_outcome_class(report);
    match outcome {
        CountedPhaseOutcome::Executed { disposition, .. } => match disposition {
            crate::ExecutionDisposition::Completed => {
                counts.completed = counts.completed.saturating_add(1);
            }
            crate::ExecutionDisposition::Passed => {
                counts.passed = counts.passed.saturating_add(1);
            }
            crate::ExecutionDisposition::Failed(()) => {
                counts.failed = counts.failed.saturating_add(1);
            }
        },
        CountedPhaseOutcome::ExecutedUnavailable { .. } => {
            counts.executed_unavailable = counts.executed_unavailable.saturating_add(1);
        }
        CountedPhaseOutcome::Unavailable(cause) => match cause {
            CountedUnavailableCause::AllowanceExhausted => {
                counts.allowance_exhausted = counts.allowance_exhausted.saturating_add(1);
            }
            CountedUnavailableCause::PreconditionFailed => {
                counts.precondition_failed = counts.precondition_failed.saturating_add(1);
            }
            CountedUnavailableCause::ProtocolRejected(_) => {
                counts.protocol_rejected = counts.protocol_rejected.saturating_add(1);
            }
            CountedUnavailableCause::BlockedBy(_) => {
                counts.blocked_by = counts.blocked_by.saturating_add(1);
            }
        },
    }
    if !matches!(
        class,
        super::PhaseOutcomeClass::Completed | super::PhaseOutcomeClass::BlockedBy
    ) {
        set_first_blocker(analysis, phase);
    }
    class
}

fn phase_outcome_class(report: &dyn crate::CountedPhaseReport) -> super::PhaseOutcomeClass {
    match report.outcome() {
        CountedPhaseOutcome::Executed { disposition, .. } => match disposition {
            crate::ExecutionDisposition::Completed => super::PhaseOutcomeClass::Completed,
            crate::ExecutionDisposition::Passed => super::PhaseOutcomeClass::Passed,
            crate::ExecutionDisposition::Failed(()) => super::PhaseOutcomeClass::Failed,
        },
        CountedPhaseOutcome::ExecutedUnavailable { .. } => {
            super::PhaseOutcomeClass::ExecutedUnavailable
        }
        CountedPhaseOutcome::Unavailable(cause) => match cause {
            CountedUnavailableCause::AllowanceExhausted => {
                super::PhaseOutcomeClass::AllowanceExhausted
            }
            CountedUnavailableCause::PreconditionFailed => {
                super::PhaseOutcomeClass::PreconditionFailed
            }
            CountedUnavailableCause::ProtocolRejected(_) => {
                super::PhaseOutcomeClass::ProtocolRejected
            }
            CountedUnavailableCause::BlockedBy(_) => super::PhaseOutcomeClass::BlockedBy,
        },
    }
}

fn classify_receipt(analysis: &mut PhaseAnalysis, receipt: &dyn CountedReceiptView) {
    receipt.visit(&mut |phase, report| {
        classify_report_at(analysis, phase, report);
    });
}

fn set_first_blocker(analysis: &mut PhaseAnalysis, phase: crate::PhaseKind) {
    if analysis.first_blocker.is_none() {
        analysis.first_blocker = Some(phase);
    }
}

const fn phase_index(phase: crate::PhaseKind) -> usize {
    match phase {
        crate::PhaseKind::Selection => 0,
        crate::PhaseKind::Realization => 1,
        crate::PhaseKind::RepairConstruction => 2,
        crate::PhaseKind::Backend => 3,
        crate::PhaseKind::Materialization => 4,
        crate::PhaseKind::Evaluation => 5,
        crate::PhaseKind::Validation => 6,
    }
}
