// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Projection of complete engine lifecycle evidence into destroy-set rows.

use constraint_solver_lns::{
    CountedWorkSpec, ExhaustedCause, ExhaustionCause, LifecycleEvent, NoQuality, PassCause,
    PassedTransaction, PhaseWorkRemaining, Problem, ProposalTerminalFacts, ProtocolRejection,
    RecordingRecorder, TerminalCause, TransactionOutcome, UnavailableCause,
};

use super::types::TrialConfiguration;
use super::{
    CandidateSetDeclaration, ExhaustionCauseEvidence, ExhaustionIssue, FixtureDeclaration,
    PassCauseEvidence, PassIssue, PassStageEvidence, ProposalStopEvidence,
    ProtocolRejectionEvidence, ReadableState, RepairStream, TerminalFailureEvidence, TerminalKind,
    TrialBoundaryEvidence, TrialIssueEvidence, TrialRow, TrialSplit, UnavailableActionIssue,
    UnavailableCauseEvidence, WorkVector,
};

#[expect(
    clippy::too_many_arguments,
    reason = "the projection names every matched trial input and typed terminal report"
)]
pub(super) fn row_from_report<P, Policy>(
    fixture: &FixtureDeclaration,
    candidate: &CandidateSetDeclaration,
    split: TrialSplit,
    stream: &RepairStream,
    root_before: ReadableState,
    root_after: ReadableState,
    project_key: impl Fn(&P::StateKey) -> ReadableState,
    initial_work: PhaseWorkRemaining<CountedWorkSpec>,
    report: constraint_solver_lns::TerminalResult<
        TrialConfiguration,
        P,
        Policy,
        RecordingRecorder<TrialConfiguration, P>,
    >,
) -> TrialRow
where
    P: Problem<Quality = NoQuality, Work = CountedWorkSpec>,
{
    let mut decided = 0_u64;
    let mut passed = 0_u64;
    let mut exhausted = 0_u64;
    let mut decided_scopes_exact = true;
    let mut issues = TrialIssueEvidence::default();
    for event in report.recorder().events() {
        if let LifecycleEvent::Transaction(transaction) = event {
            for unavailable in &transaction.unavailable {
                issues.unavailable_actions.push(UnavailableActionIssue {
                    transaction: transaction.transaction.get(),
                    action_ordinal: unavailable.action_ordinal.get(),
                    cause: unavailable_cause(unavailable.cause),
                });
            }
            if let Some(terminal) = &transaction.terminal {
                issues
                    .proposal_stops
                    .push((transaction.transaction.get(), proposal_stop(terminal)));
            }
            match &transaction.outcome {
                TransactionOutcome::Decided(outcome) => {
                    decided = decided.saturating_add(1);
                    decided_scopes_exact &=
                        outcome.candidate_facts.relations().realized().len() == fixture.exact_k();
                }
                TransactionOutcome::Passed(outcome) => {
                    passed = passed.saturating_add(1);
                    issues
                        .passes
                        .push(pass_issue(transaction.transaction.get(), outcome));
                }
                TransactionOutcome::Exhausted(outcome) => {
                    exhausted = exhausted.saturating_add(1);
                    issues.exhaustions.push(ExhaustionIssue {
                        transaction: transaction.transaction.get(),
                        cause: exhaustion_cause(&outcome.cause),
                    });
                }
            }
        }
    }
    let terminal = terminal_kind(&report.cause);
    issues.terminal_failure = terminal_failure(&report.cause);
    let checked = !matches!(
        terminal,
        TerminalKind::ContractViolation | TerminalKind::PhaseWorkAccountingRejected
    );
    let boundary = boundary_evidence(&report, &root_before, project_key);
    TrialRow {
        fixture_id: fixture.fixture_id().clone(),
        set_label: candidate.label().clone(),
        sources: candidate.sources().to_vec(),
        proposed_orders: candidate.proposed_orders().to_vec(),
        canonical_set: candidate.members().to_vec(),
        split,
        stream: stream.clone(),
        root_before,
        root_after,
        boundary,
        best_violations: report.best.score().violations().get(),
        reached_target: report.best.score().is_feasible(),
        iterations: report.iterations,
        decided,
        passed,
        exhausted,
        work: used_work(&initial_work, &report.phase_work_remaining),
        terminal,
        rng: report.rng.clone(),
        issues,
        checked,
        decided_scopes_exact,
        replay_confirmed: false,
    }
}

fn boundary_evidence<P, Policy>(
    report: &constraint_solver_lns::TerminalResult<
        TrialConfiguration,
        P,
        Policy,
        RecordingRecorder<TrialConfiguration, P>,
    >,
    declared_root: &ReadableState,
    project_key: impl Fn(&P::StateKey) -> ReadableState,
) -> TrialBoundaryEvidence
where
    P: Problem<Quality = NoQuality, Work = CountedWorkSpec>,
{
    let events = report.recorder().events();
    let mut evidence = TrialBoundaryEvidence {
        engine_initial: declared_root.clone(),
        start_rng: report.rng.clone(),
        terminal_rng: report.rng.clone(),
        lifecycle_order_valid: false,
    };
    let (Some(LifecycleEvent::Start(start)), Some(LifecycleEvent::Terminal(terminal))) =
        (events.first(), events.last())
    else {
        return evidence;
    };
    evidence.engine_initial = project_key(&start.initial.key);
    evidence.start_rng = start.rng.clone();
    evidence.terminal_rng = terminal.rng.clone();
    evidence.lifecycle_order_valid = events[1..events.len().saturating_sub(1)]
        .iter()
        .all(|event| matches!(event, LifecycleEvent::Transaction(_)))
        && start.initial.ordinal.get() == 0
        && start.configuration == report.configuration
        && terminal.cause == report.cause
        && terminal.iterations == report.iterations
        && terminal.budget_remaining == report.budget_remaining
        && terminal.rng == report.rng
        && terminal.phase_work_budget == report.phase_work_budget
        && terminal.phase_work_remaining == report.phase_work_remaining;
    evidence
}

fn unavailable_cause(cause: UnavailableCause) -> UnavailableCauseEvidence {
    match cause {
        UnavailableCause::Inapplicable => UnavailableCauseEvidence::Inapplicable,
        UnavailableCause::BackendUnavailable => UnavailableCauseEvidence::BackendUnavailable,
    }
}

fn pass_issue<P: Problem>(transaction: u64, pass: &PassedTransaction<P>) -> PassIssue {
    let stage = match pass {
        PassedTransaction::PreMaterialization(_) => PassStageEvidence::PreMaterialization,
        PassedTransaction::Materialized(_) => PassStageEvidence::Materialized,
    };
    let cause = match pass.cause() {
        PassCause::PhasePassed => PassCauseEvidence::PhasePassed,
        PassCause::PhaseFailed => PassCauseEvidence::PhaseFailed,
        PassCause::PhaseUnavailable => PassCauseEvidence::PhaseUnavailable,
    };
    PassIssue {
        transaction,
        iteration: pass.iteration().get(),
        stage,
        cause,
    }
}

fn exhaustion_cause<P: Problem>(cause: &ExhaustedCause<P>) -> ExhaustionCauseEvidence {
    match cause {
        ExhaustedCause::InvalidCandidateSubmission(_) => {
            ExhaustionCauseEvidence::InvalidCandidateSubmission
        }
        ExhaustedCause::Proposer(ExhaustionCause::PhaseWorkExhausted) => {
            ExhaustionCauseEvidence::PhaseWorkExhausted
        }
        ExhaustedCause::Proposer(ExhaustionCause::PhaseWorkAccountingRejected) => {
            ExhaustionCauseEvidence::PhaseWorkAccountingRejected
        }
        ExhaustedCause::Proposer(ExhaustionCause::ProtocolRejected(rejection)) => {
            ExhaustionCauseEvidence::ProtocolRejected(protocol_rejection(*rejection))
        }
    }
}

fn protocol_rejection(cause: ProtocolRejection) -> ProtocolRejectionEvidence {
    match cause {
        ProtocolRejection::NestedOperatorPortfolio => {
            ProtocolRejectionEvidence::NestedOperatorPortfolio
        }
        ProtocolRejection::InvalidOperatorCapability => {
            ProtocolRejectionEvidence::InvalidOperatorCapability
        }
        ProtocolRejection::InvalidSelectionComposition => {
            ProtocolRejectionEvidence::InvalidSelectionComposition
        }
        ProtocolRejection::InvalidActionCapability => {
            ProtocolRejectionEvidence::InvalidActionCapability
        }
        ProtocolRejection::InvalidRequestedRelation => {
            ProtocolRejectionEvidence::InvalidRequestedRelation
        }
        ProtocolRejection::InvalidChangedRelation => {
            ProtocolRejectionEvidence::InvalidChangedRelation
        }
        ProtocolRejection::InvalidCandidateSubmission => {
            ProtocolRejectionEvidence::InvalidCandidateSubmission
        }
    }
}

fn proposal_stop<P: Problem>(facts: &ProposalTerminalFacts<P>) -> ProposalStopEvidence {
    match facts {
        ProposalTerminalFacts::Stopped { .. } => ProposalStopEvidence::Stopped,
        ProposalTerminalFacts::AccountingRejected { .. } => {
            ProposalStopEvidence::AccountingRejected
        }
        ProposalTerminalFacts::SelectionCompositionRejected { .. } => {
            ProposalStopEvidence::SelectionCompositionRejected
        }
        ProposalTerminalFacts::OperatorSelectionRejected { .. } => {
            ProposalStopEvidence::OperatorSelectionRejected
        }
        ProposalTerminalFacts::OperatorSelectionAccountingRejected { .. } => {
            ProposalStopEvidence::OperatorSelectionAccountingRejected
        }
    }
}

fn terminal_failure<P: Problem>(cause: &TerminalCause<P>) -> Option<TerminalFailureEvidence> {
    match cause {
        TerminalCause::BudgetExhausted
        | TerminalCause::FeasibilityReached { .. }
        | TerminalCause::TargetReached { .. } => None,
        TerminalCause::PhaseWorkExhausted { budget_remaining } => {
            Some(TerminalFailureEvidence::PhaseWorkExhausted {
                budget_remaining: *budget_remaining,
            })
        }
        TerminalCause::PhaseWorkAccountingRejected { budget_remaining } => {
            Some(TerminalFailureEvidence::PhaseWorkAccountingRejected {
                budget_remaining: *budget_remaining,
            })
        }
        TerminalCause::ContractViolation(
            constraint_solver_lns::ContractViolation::InvalidCandidateSubmission(_),
        ) => Some(TerminalFailureEvidence::InvalidCandidateSubmission),
        TerminalCause::ContractViolation(
            constraint_solver_lns::ContractViolation::ProposalProtocol(_),
        ) => Some(TerminalFailureEvidence::ProposalProtocolRejected),
        TerminalCause::Abandoned { budget_remaining } => Some(TerminalFailureEvidence::Abandoned {
            budget_remaining: *budget_remaining,
        }),
        TerminalCause::Stagnated {
            budget_remaining,
            since_best,
        } => Some(TerminalFailureEvidence::Stagnated {
            budget_remaining: *budget_remaining,
            since_best: *since_best,
        }),
    }
}

fn terminal_kind<P: Problem>(cause: &TerminalCause<P>) -> TerminalKind {
    match cause {
        TerminalCause::BudgetExhausted => TerminalKind::BudgetExhausted,
        TerminalCause::PhaseWorkExhausted { .. } => TerminalKind::PhaseWorkExhausted,
        TerminalCause::PhaseWorkAccountingRejected { .. } => {
            TerminalKind::PhaseWorkAccountingRejected
        }
        TerminalCause::ContractViolation(_) => TerminalKind::ContractViolation,
        TerminalCause::Abandoned { .. } => TerminalKind::Abandoned,
        TerminalCause::FeasibilityReached { .. } => TerminalKind::FeasibilityReached,
        TerminalCause::TargetReached { .. } => TerminalKind::TargetReached,
        TerminalCause::Stagnated { .. } => TerminalKind::Stagnated,
    }
}

fn used_work(
    initial: &PhaseWorkRemaining<CountedWorkSpec>,
    remaining: &PhaseWorkRemaining<CountedWorkSpec>,
) -> WorkVector {
    WorkVector {
        selection: initial
            .selection()
            .0
            .saturating_sub(remaining.selection().0),
        realization: initial
            .realization()
            .0
            .saturating_sub(remaining.realization().0),
        repair_construction: initial
            .repair_construction()
            .0
            .saturating_sub(remaining.repair_construction().0),
        backend: initial.backend().0.saturating_sub(remaining.backend().0),
        materialization: initial
            .materialization()
            .0
            .saturating_sub(remaining.materialization().0),
        evaluation: initial
            .evaluation()
            .0
            .saturating_sub(remaining.evaluation().0),
        validation: initial
            .validation()
            .0
            .saturating_sub(remaining.validation().0),
    }
}
