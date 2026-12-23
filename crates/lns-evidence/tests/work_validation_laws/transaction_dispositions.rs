// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Transaction-disposition replay laws for counted phase work.

use super::*;
use constraint_solver_lns_evidence::{
    ActionEvidence, ActionOrdinal, CandidateEvidence, CandidateOrdinal, DecisionOutcome,
    IterationOrdinal,
};

fn passed_evidence(cause: PassCause, disposition: ExecutionDisposition<()>) -> Evidence {
    let budget = remaining([3; 7]);
    let (receipt, receipt_remaining) = stopping_receipt(disposition);
    evidence(
        budget,
        transaction(
            TransactionOutcome::Passed {
                iteration: IterationOrdinal::new(0),
                attempted: None,
                cause,
                final_validation_failure: None,
            },
            Some(receipt),
            None,
            receipt_remaining.clone(),
        ),
        TerminalCause::TargetReached { remaining: 0 },
        receipt_remaining,
    )
}

fn decided_evidence(receipt: Receipt, receipt_remaining: Remaining) -> Evidence {
    let budget = remaining([3; 7]);
    let action = ActionOrdinal::new(0);
    evidence(
        budget,
        transaction(
            TransactionOutcome::Decided {
                iteration: IterationOrdinal::new(0),
                action: ActionEvidence {
                    ordinal: action,
                    value: (),
                },
                candidate: CandidateEvidence {
                    action,
                    ordinal: CandidateOrdinal::new(0),
                    value: (),
                },
                candidate_facts: (),
                evaluation: (),
                state: StateEvidence {
                    ordinal: StateOrdinal::new(1),
                    key: (),
                },
                candidate_score: score(),
                current: StateEvidence {
                    ordinal: StateOrdinal::new(0),
                    key: (),
                },
                current_score: score(),
                best_score: score(),
                outcome: DecisionOutcome::Rejected,
            },
            Some(receipt),
            None,
            receipt_remaining.clone(),
        ),
        TerminalCause::TargetReached { remaining: 0 },
        receipt_remaining,
    )
}

#[test]
fn counted_replay_accepts_direct_pass_and_failure_receipts() {
    passed_evidence(PassCause::PhasePassed, ExecutionDisposition::Passed)
        .validate_with_work(&CountedWorkValidationPolicy)
        .expect("phase pass cause agrees with the first stopping receipt");
    passed_evidence(PassCause::PhaseFailed, ExecutionDisposition::Failed(()))
        .validate_with_work(&CountedWorkValidationPolicy)
        .expect("phase failure cause agrees with the first stopping receipt");
}

#[test]
fn counted_replay_adapter_accepts_a_phase_pass_receipt() {
    let record = passed_evidence(PassCause::PhasePassed, ExecutionDisposition::Passed);
    let wire = serde_json::to_value(record).expect("serializes");
    decode(wire)
        .expect("JSON parses")
        .expect("the counted adapter preserves the phase pass disposition");
}

#[test]
fn counted_replay_rejects_pass_and_failure_cause_swaps() {
    let pass = passed_evidence(PassCause::PhasePassed, ExecutionDisposition::Passed);
    let mut pass_wire = serde_json::to_value(pass).expect("serializes");
    pass_wire["transactions"][0]["outcome"]["data"]["cause"] = serde_json::json!("phase_failed");
    let pass_error = decode(pass_wire)
        .expect("JSON parses")
        .expect_err("a phase-pass receipt cannot claim phase failure");
    assert!(format!("{pass_error:?}").contains("TransactionPassCauseMismatch"));

    let failure = passed_evidence(PassCause::PhaseFailed, ExecutionDisposition::Failed(()));
    let mut failure_wire = serde_json::to_value(failure).expect("serializes");
    failure_wire["transactions"][0]["outcome"]["data"]["cause"] =
        serde_json::json!("phase_unavailable");
    let failure_error = decode(failure_wire)
        .expect("JSON parses")
        .expect_err("a phase-failure receipt cannot claim phase unavailability");
    assert!(format!("{failure_error:?}").contains("TransactionPassCauseMismatch"));
}

#[test]
fn counted_replay_rejects_pass_without_a_stopping_receipt() {
    let (receipt, receipt_remaining) = completed_receipt();
    let record = evidence(
        remaining([3; 7]),
        transaction(
            TransactionOutcome::Passed {
                iteration: IterationOrdinal::new(0),
                attempted: None,
                cause: PassCause::PhasePassed,
                final_validation_failure: None,
            },
            Some(receipt),
            None,
            receipt_remaining.clone(),
        ),
        TerminalCause::TargetReached { remaining: 0 },
        receipt_remaining,
    );
    let error = record
        .validate_with_work(&CountedWorkValidationPolicy)
        .expect_err("a charged pass requires a stopping receipt condition");
    assert!(format!("{error:?}").contains("TransactionPassWithoutStoppingReceipt"));
}

#[test]
fn counted_replay_rejects_decided_outcome_with_a_stopping_receipt() {
    let (receipt, receipt_remaining) = stopping_receipt(ExecutionDisposition::Passed);
    let error = decided_evidence(receipt, receipt_remaining)
        .validate_with_work(&CountedWorkValidationPolicy)
        .expect_err("a decided transaction cannot retain a stopped phase suffix");
    assert!(format!("{error:?}").contains("DecidedTransactionHasStoppingReceipt"));
}
