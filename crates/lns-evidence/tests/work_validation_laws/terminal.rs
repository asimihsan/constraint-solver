// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn accounting_error() -> PhaseAccountingErrorEvidence<u64, u64, (), (), CountedWorkErrorEvidence> {
    PhaseAccountingErrorEvidence::InvalidUsed {
        allowance: 3,
        used: 4,
        cause: CountedWorkErrorEvidence {
            allowance: 3,
            used: 4,
        },
    }
}

#[test]
fn charged_pass_requires_a_receipt_after_json_decode() {
    let budget = remaining([3; 7]);
    let record = evidence(
        budget.clone(),
        transaction(
            TransactionOutcome::Passed {
                iteration: constraint_solver_lns_evidence::IterationOrdinal::new(0),
                attempted: None,
                cause: PassCause::PhaseUnavailable,
                final_validation_failure: None,
            },
            None,
            None,
            budget.clone(),
        ),
        TerminalCause::TargetReached { remaining: 0 },
        budget,
    );
    let mut wire = serde_json::to_value(record).expect("serializes");
    wire["transactions"][0]["phase_work"]["data"]["receipt"] = serde_json::Value::Null;
    decode(wire)
        .expect("JSON parses")
        .expect_err("a passed transaction requires its work receipt");
}

#[test]
fn stopped_terminal_must_repeat_the_transaction_receipt() {
    let mut wire = serde_json::to_value(exhaustion_evidence()).expect("serializes");
    wire["transactions"][0]["phase_work"]["data"]["terminal"]["data"]["receipt"]["selection"]["allowance"] =
        serde_json::json!(1_u64);
    decode(wire)
        .expect("JSON parses")
        .expect_err("stopped terminal repeats its transaction receipt");
}

#[test]
fn accounting_rejection_is_the_only_terminal_without_a_receipt() {
    let mut wire = serde_json::to_value(accounting_rejection_evidence(accounting_error()))
        .expect("serializes");
    wire["transactions"][0]["phase_work"]["data"]["receipt"] =
        serde_json::to_value(blocked_receipt()).expect("receipt serializes");
    decode(wire)
        .expect("JSON parses")
        .expect_err("accounting rejection is the only receipt-free terminal");
}

#[test]
fn accounting_rejection_retains_and_replays_exact_error() {
    accounting_rejection_evidence(accounting_error())
        .validate_with_work(&CountedWorkValidationPolicy)
        .expect("the retained exact error matches replay");
}

#[test]
fn accounting_rejection_analysis_separates_prefix_from_invalid_report() {
    let record = accounting_rejection_evidence(accounting_error());
    let analysis = constraint_solver_lns_evidence::analyze_counted_run_with_work(&record)
        .expect("the counted rejection replays before analysis");
    assert_eq!(analysis.phases().accounting_rejections, 1);
    let [detail] = analysis.phases().accounting_rejection_details.as_slice() else {
        panic!("one typed rejection detail");
    };
    assert_eq!(analysis.phases().phases[0].reports, 1);
    assert_eq!(analysis.phases().phases[1].reports, 0);
    assert_eq!(
        detail.invalid_phase,
        constraint_solver_lns_evidence::PhaseKind::Realization
    );
    assert_eq!(detail.accepted_prefix.len(), 1);
    assert_eq!(
        detail.accepted_prefix[0],
        constraint_solver_lns_evidence::PhaseOutcomeClass::Completed
    );
    assert_eq!(
        detail.invalid_report,
        constraint_solver_lns_evidence::PhaseOutcomeClass::Completed
    );
    assert!(matches!(
        detail.error,
        constraint_solver_lns_evidence::CountedAccountingError::InvalidUsed {
            phase: constraint_solver_lns_evidence::PhaseKind::Realization,
            allowance: 3,
            used: 4,
            ..
        }
    ));
}

#[test]
fn analyzer_rejects_structurally_valid_but_work_invalid_evidence() {
    let record = exhaustion_evidence();
    let mut transaction = record.transactions()[0].clone();
    let constraint_solver_lns_evidence::LifecyclePhaseEvidence::Transaction(work) =
        &mut transaction.phase_work
    else {
        panic!("fixture transaction has a transaction work boundary");
    };
    work.remaining.selection = 1;
    let malformed = Evidence::try_new(
        record.start().clone(),
        vec![transaction],
        record.terminal().clone(),
    )
    .expect("ordinary structural validation does not replay work");
    let error = constraint_solver_lns_evidence::analyze_counted_run_with_work(&malformed)
        .expect_err("invalid work must produce no analysis");
    assert_eq!(
        error,
        WorkValidationError::Transaction {
            transaction: 0,
            error: constraint_solver_lns_evidence::CountedWorkValidationError::RemainingMismatch {
                expected: remaining([0, 3, 3, 3, 3, 3, 3]),
                observed: remaining([1, 3, 3, 3, 3, 3, 3]),
            },
        }
    );
}

#[test]
fn counted_analysis_retains_named_snapshots_and_first_blocker() {
    let record = exhaustion_evidence();
    let analysis = constraint_solver_lns_evidence::analyze_counted_run_with_work(&record)
        .expect("counted exhaustion replays before analysis");
    let constraint_solver_lns_evidence::RemainingSnapshots::Counted(snapshots) =
        analysis.work().remaining()
    else {
        panic!("counted analysis retains named snapshots");
    };
    assert_eq!(snapshots.initial.selection, 0);
    assert_eq!(snapshots.transaction_boundaries.len(), 1);
    assert_eq!(snapshots.final_boundary.selection, 0);
    assert_eq!(
        analysis.phases().first_blocker,
        Some(constraint_solver_lns_evidence::PhaseKind::Selection)
    );
}

#[test]
fn accounting_rejection_error_operand_mutation_fails_json_decode() {
    let mut wire = serde_json::to_value(accounting_rejection_evidence(accounting_error()))
        .expect("serializes");
    wire["transactions"][0]["phase_work"]["data"]["terminal"]["data"]["rejection"]["data"]["error"]
        ["data"]["data"]["cause"]["used"] = serde_json::json!(99_u64);
    decode(wire)
        .expect("JSON parses")
        .expect_err("retained accounting error matches invalid report");
}

fn operator_accounting_record(
    outcome_cause: constraint_solver_lns_evidence::ProtocolRejection,
) -> Evidence {
    let budget = remaining([3; 7]);
    let invalid = Report {
        allowance: 3,
        outcome: PhaseWorkOutcome::ExecutedUnavailable {
            used: 4,
            cause: PhaseUnavailableCause::ProtocolRejected(
                constraint_solver_lns_evidence::ProtocolRejection::InvalidOperatorCapability,
            ),
        },
    };
    let rejection = Rejection::Selection {
        invalid,
        error: WorkError::Selection(accounting_error()),
        remaining: budget.clone(),
    };
    let mut event = transaction(
        TransactionOutcome::Exhausted {
            cause: ExhaustionCause::ProtocolRejected(outcome_cause),
        },
        None,
        Some(
            ExactProposalTerminalEvidence::OperatorSelectionAccountingRejected {
                progress: (),
                rejection: (),
                accounting: rejection,
            },
        ),
        budget.clone(),
    );
    event.selected_operator = Some(selected_operator(1));
    evidence(
        budget.clone(),
        event,
        TerminalCause::ProposalProtocol {
            cause: outcome_cause,
        },
        budget,
    )
}

#[test]
fn operator_accounting_rejection_requires_its_exact_protocol_cause() {
    operator_accounting_record(
        constraint_solver_lns_evidence::ProtocolRejection::InvalidOperatorCapability,
    )
    .validate_with_work(&CountedWorkValidationPolicy)
    .expect("matching invalid report and outcome retain one typed cause");

    assert!(
        operator_accounting_record(
            constraint_solver_lns_evidence::ProtocolRejection::NestedOperatorPortfolio,
        )
        .validate_with_work(&CountedWorkValidationPolicy)
        .is_err(),
        "a different protocol cause cannot reuse the retained accounting rejection"
    );
}
