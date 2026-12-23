// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Stateful counted-work validation laws and malformed wire mutants.

#![allow(clippy::expect_used, reason = "law scaffolding fails loudly")]

use constraint_solver_lns::{
    DeterministicRng, FeasibilityFirstScore, ReproducibleRng as _, ViolationCount,
};
use constraint_solver_lns_evidence::{
    AcceptancePolicyEvidence, AccountingRejectionEvidence, CountedWorkErrorEvidence,
    CountedWorkValidationPolicy, ExactProposalTerminalEvidence, ExecutionDisposition,
    ExhaustionCause, LifecyclePhaseEvidence, PassCause, PhaseAccountingErrorEvidence,
    PhaseUnavailableCause, PhaseWorkEvidence, PhaseWorkOutcome, PhaseWorkRemainingEvidence,
    PhaseWorkVectorEvidence, RunEvidenceV2, RunOrdinal, RunStartEvidence, RunWorkEvidence,
    StateEvidence, StateOrdinal, TerminalCause, TerminalEvidence, TerminalWorkEvidence,
    TransactionEvidence, TransactionOrdinal, TransactionOutcome, TransactionWorkEvidence,
    WorkAccountingErrorEvidence, WorkValidationError,
};

#[path = "work_validation_laws/terminal.rs"]
mod terminal;
#[path = "work_validation_laws/transaction_dispositions.rs"]
mod transaction_dispositions;

type Score = FeasibilityFirstScore<u64>;
type Report = PhaseWorkEvidence<u64, u64, (), ()>;
type Receipt = PhaseWorkVectorEvidence<Report, Report, Report, Report, Report, Report, Report>;
type Remaining = PhaseWorkRemainingEvidence<u64, u64, u64, u64, u64, u64, u64>;
type PhaseError = PhaseAccountingErrorEvidence<u64, u64, (), (), CountedWorkErrorEvidence>;
type WorkError = WorkAccountingErrorEvidence<
    PhaseError,
    PhaseError,
    PhaseError,
    PhaseError,
    PhaseError,
    PhaseError,
    PhaseError,
>;
type Rejection = AccountingRejectionEvidence<
    Report,
    Report,
    Report,
    Report,
    Report,
    Report,
    Report,
    WorkError,
    Remaining,
>;
type Terminal = ExactProposalTerminalEvidence<(), Receipt, Rejection, Remaining, (), ()>;
type WorkEnvelope = LifecyclePhaseEvidence<
    RunWorkEvidence<(), Remaining>,
    TransactionWorkEvidence<Receipt, Terminal, Remaining>,
    TerminalWorkEvidence<Remaining>,
>;
type Evidence = RunEvidenceV2<String, (), (), (), (), u64, (), WorkEnvelope, (), (), ()>;

fn remaining(values: [u64; 7]) -> Remaining {
    Remaining {
        selection: values[0],
        realization: values[1],
        repair_construction: values[2],
        backend: values[3],
        materialization: values[4],
        evaluation: values[5],
        validation: values[6],
    }
}

fn report(allowance: u64, used: u64) -> Report {
    executed(allowance, used, ExecutionDisposition::Completed)
}

fn executed(allowance: u64, used: u64, disposition: ExecutionDisposition<()>) -> Report {
    Report {
        allowance,
        outcome: PhaseWorkOutcome::Executed { used, disposition },
    }
}

fn stopping_receipt(disposition: ExecutionDisposition<()>) -> (Receipt, Remaining) {
    let remaining = remaining([2, 3, 3, 3, 3, 3, 3]);
    (
        Receipt {
            selection: executed(3, 1, disposition),
            realization: blocked(3),
            repair_construction: blocked(3),
            backend: blocked(3),
            materialization: blocked(3),
            evaluation: blocked(3),
            validation: blocked(3),
        },
        remaining,
    )
}

fn completed_receipt() -> (Receipt, Remaining) {
    (
        Receipt {
            selection: report(3, 1),
            realization: report(3, 0),
            repair_construction: report(3, 0),
            backend: report(3, 0),
            materialization: report(3, 0),
            evaluation: report(3, 0),
            validation: report(3, 0),
        },
        remaining([2, 3, 3, 3, 3, 3, 3]),
    )
}

fn arbitration_unavailable_receipt() -> (Receipt, Remaining) {
    let remaining = remaining([1, 3, 3, 3, 3, 3, 3]);
    (
        Receipt {
            selection: Report {
                allowance: 3,
                outcome: PhaseWorkOutcome::ExecutedUnavailable {
                    used: 2,
                    cause: PhaseUnavailableCause::ProtocolRejected(
                        constraint_solver_lns_evidence::ProtocolRejection::InvalidOperatorCapability,
                    ),
                },
            },
            realization: blocked(3),
            repair_construction: blocked(3),
            backend: blocked(3),
            materialization: blocked(3),
            evaluation: blocked(3),
            validation: blocked(3),
        },
        remaining,
    )
}

fn blocked(allowance: u64) -> Report {
    Report {
        allowance,
        outcome: PhaseWorkOutcome::Unavailable(PhaseUnavailableCause::BlockedBy(
            constraint_solver_lns_evidence::PhaseKind::Selection,
        )),
    }
}

fn blocked_receipt() -> Receipt {
    Receipt {
        selection: PhaseWorkEvidence {
            allowance: 0,
            outcome: PhaseWorkOutcome::Unavailable(PhaseUnavailableCause::AllowanceExhausted),
        },
        realization: blocked(3),
        repair_construction: blocked(3),
        backend: blocked(3),
        materialization: blocked(3),
        evaluation: blocked(3),
        validation: blocked(3),
    }
}

fn score() -> Score {
    FeasibilityFirstScore::new(ViolationCount::new(0), 0)
}

fn rng() -> constraint_solver_lns::RngEvidence {
    DeterministicRng::new(7).evidence()
}

fn selected_operator(draws: u128) -> constraint_solver_lns_evidence::SelectedOperatorEvidence {
    let mut selection = DeterministicRng::new(7).fork("portfolio-selection");
    selection.advance(draws);
    constraint_solver_lns_evidence::SelectedOperatorEvidence {
        ordinal: 1,
        operator: "random-k".to_owned(),
        portfolio: vec!["conflicted-k".to_owned(), "random-k".to_owned()],
        selection_rng: Some(selection.evidence()),
    }
}

type Event = TransactionEvidence<(), (), (), u64, (), (), WorkEnvelope, (), ()>;

fn transaction(
    outcome: TransactionOutcome<(), (), (), u64, (), (), (), ()>,
    receipt: Option<Receipt>,
    terminal: Option<Terminal>,
    remaining: Remaining,
) -> Event {
    TransactionEvidence {
        transaction: TransactionOrdinal::new(0),
        current: StateEvidence {
            ordinal: StateOrdinal::new(0),
            key: (),
        },
        unavailable: Vec::new(),
        selected_operator: None,
        outcome,
        phase_work: LifecyclePhaseEvidence::Transaction(TransactionWorkEvidence {
            receipt,
            terminal,
            remaining,
        }),
    }
}

fn evidence(
    budget: Remaining,
    event: Event,
    terminal_cause: TerminalCause<(), (), (), ()>,
    terminal_remaining: Remaining,
) -> Evidence {
    let iterations = u64::from(!matches!(
        &event.outcome,
        TransactionOutcome::Exhausted { .. }
    ));
    RunEvidenceV2::try_new(
        RunStartEvidence {
            run: RunOrdinal::new(0),
            configuration: "counted-work".to_owned(),
            inventory: (),
            initial: StateEvidence {
                ordinal: StateOrdinal::new(0),
                key: (),
            },
            initial_score: score(),
            budget_iterations: iterations,
            acceptance: AcceptancePolicyEvidence::Greedy,
            rng: rng(),
            phase_work: LifecyclePhaseEvidence::Start(RunWorkEvidence {
                setup_evaluation: (),
                phase_budget: budget.clone(),
            }),
        },
        vec![event],
        TerminalEvidence {
            cause: terminal_cause,
            iterations,
            transactions: 1,
            current: StateEvidence {
                ordinal: StateOrdinal::new(0),
                key: (),
            },
            budget_remaining: 0,
            rng: rng(),
            phase_work: LifecyclePhaseEvidence::Terminal(TerminalWorkEvidence {
                phase_budget: budget,
                phase_remaining: terminal_remaining,
            }),
        },
    )
    .expect("ordinary evidence is structurally valid")
}

fn exhaustion_evidence() -> Evidence {
    let budget = remaining([0, 3, 3, 3, 3, 3, 3]);
    let receipt = blocked_receipt();
    evidence(
        budget.clone(),
        transaction(
            TransactionOutcome::Exhausted {
                cause: ExhaustionCause::PhaseWorkExhausted,
            },
            Some(receipt.clone()),
            Some(ExactProposalTerminalEvidence::Stopped {
                progress: (),
                receipt,
                remaining: budget.clone(),
            }),
            budget.clone(),
        ),
        TerminalCause::PhaseWorkExhausted { remaining: 0 },
        budget,
    )
}

fn accounting_rejection_evidence(error: PhaseError) -> Evidence {
    let budget = remaining([3; 7]);
    let last_valid = remaining([2, 3, 3, 3, 3, 3, 3]);
    let rejection = Rejection::Realization {
        selection: report(3, 1),
        invalid: report(3, 4),
        error: WorkError::Realization(error),
        remaining: last_valid.clone(),
    };
    evidence(
        budget,
        transaction(
            TransactionOutcome::Exhausted {
                cause: ExhaustionCause::PhaseWorkAccountingRejected,
            },
            None,
            Some(ExactProposalTerminalEvidence::AccountingRejected {
                progress: (),
                rejection,
            }),
            last_valid.clone(),
        ),
        TerminalCause::PhaseWorkAccountingRejected { remaining: 0 },
        last_valid,
    )
}

fn decode(
    value: serde_json::Value,
) -> Result<
    Result<
        Evidence,
        WorkValidationError<constraint_solver_lns_evidence::CountedWorkValidationError>,
    >,
    serde_json::Error,
> {
    let wire = serde_json::to_vec(&value)?;
    let mut deserializer = serde_json::Deserializer::from_slice(&wire);
    Evidence::deserialize_with_work(&mut deserializer, &CountedWorkValidationPolicy)
}

#[test]
fn allowance_exhaustion_establishes_first_blocker_and_validates_suffix() {
    exhaustion_evidence()
        .validate_with_work(&CountedWorkValidationPolicy)
        .expect("exhaustion must establish a blocked suffix");
}

#[test]
fn operator_rejection_replays_executed_arbitration_once() {
    let budget = remaining([3; 7]);
    let (receipt, after) = arbitration_unavailable_receipt();
    let record = evidence(
        budget,
        {
            let mut transaction = transaction(
            TransactionOutcome::Exhausted {
                cause: ExhaustionCause::ProtocolRejected(
                    constraint_solver_lns_evidence::ProtocolRejection::InvalidOperatorCapability,
                ),
            },
            Some(receipt.clone()),
            Some(ExactProposalTerminalEvidence::OperatorSelectionRejected {
                progress: (),
                receipt,
                remaining: after.clone(),
                rejection: (),
            }),
            after.clone(),
        );
            transaction.selected_operator = Some(selected_operator(1));
            transaction
        },
        TerminalCause::ProposalProtocol {
            cause: constraint_solver_lns_evidence::ProtocolRejection::InvalidOperatorCapability,
        },
        after,
    );
    record
        .validate_with_work(&CountedWorkValidationPolicy)
        .expect("arbitration-only executed-unavailable work replays exactly once");
}

#[test]
fn operator_rejection_rejects_impossible_outcome_cause_and_receipt_combinations() {
    let budget = remaining([3; 7]);
    let (valid_receipt, valid_after) = arbitration_unavailable_receipt();
    let build = |outcome, terminal_cause, receipt: Receipt, after: Remaining| {
        let mut event = transaction(
            outcome,
            Some(receipt.clone()),
            Some(ExactProposalTerminalEvidence::OperatorSelectionRejected {
                progress: (),
                receipt,
                remaining: after.clone(),
                rejection: (),
            }),
            after.clone(),
        );
        event.selected_operator = Some(selected_operator(1));
        evidence(budget.clone(), event, terminal_cause, after)
    };
    let passed = build(
        TransactionOutcome::Passed {
            iteration: constraint_solver_lns_evidence::IterationOrdinal::new(0),
            attempted: None,
            cause: PassCause::PhaseUnavailable,
            final_validation_failure: None,
        },
        TerminalCause::BudgetExhausted,
        valid_receipt.clone(),
        valid_after.clone(),
    );
    let wrong_cause = build(
        TransactionOutcome::Exhausted {
            cause: ExhaustionCause::ProtocolRejected(
                constraint_solver_lns_evidence::ProtocolRejection::NestedOperatorPortfolio,
            ),
        },
        TerminalCause::ProposalProtocol {
            cause: constraint_solver_lns_evidence::ProtocolRejection::NestedOperatorPortfolio,
        },
        valid_receipt,
        valid_after,
    );
    let (failed_receipt, failed_after) = stopping_receipt(ExecutionDisposition::Failed(()));
    let wrong_receipt = build(
        TransactionOutcome::Exhausted {
            cause: ExhaustionCause::ProtocolRejected(
                constraint_solver_lns_evidence::ProtocolRejection::InvalidOperatorCapability,
            ),
        },
        TerminalCause::ProposalProtocol {
            cause: constraint_solver_lns_evidence::ProtocolRejection::InvalidOperatorCapability,
        },
        failed_receipt,
        failed_after,
    );
    for invalid in [passed, wrong_cause, wrong_receipt] {
        assert!(
            invalid
                .validate_with_work(&CountedWorkValidationPolicy)
                .is_err()
        );
    }
}
