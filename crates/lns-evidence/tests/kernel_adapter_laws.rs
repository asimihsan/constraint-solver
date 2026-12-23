// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Wire laws for generic kernel-adapter operands.

use constraint_solver_lns_evidence::{
    AccountingRejectionEvidence, CandidateValidationError, DistinctPrivateBindingEvidence,
    ExactProposalTerminalEvidence, ExecutionDisposition, OperatorSelectionErrorEvidence,
    OperatorSelectionRejectionEvidence, PhaseAccountingErrorEvidence, PhaseUnavailableCause,
    PhaseWorkEvidence, PhaseWorkOutcome, ProposalProgressEvidence, ProtocolRejection,
    SelectedOperatorEvidence, WorkAccountingErrorEvidence,
};

#[test]
fn every_operator_binding_projection_retains_typed_comparator_operands() {
    let variants = vec![
        OperatorSelectionErrorEvidence::RunBindingMismatch {
            expected: 4,
            observed: 7,
        },
        OperatorSelectionErrorEvidence::PortfolioBindingMismatch {
            expected: vec!["first".to_owned()],
            observed: vec!["foreign".to_owned()],
        },
        OperatorSelectionErrorEvidence::MenuBindingMismatch {
            expected: 3,
            observed: 3,
            private_binding: DistinctPrivateBindingEvidence::Distinct,
        },
        OperatorSelectionErrorEvidence::TransactionMismatch {
            expected: 3,
            observed: 4,
        },
        OperatorSelectionErrorEvidence::TransactionScopeMismatch {
            expected: 3,
            observed: 3,
            private_binding: DistinctPrivateBindingEvidence::Distinct,
        },
        OperatorSelectionErrorEvidence::DescriptorMismatch {
            ordinal: 1,
            expected: Some("second".to_owned()),
            observed: "foreign".to_owned(),
        },
        OperatorSelectionErrorEvidence::CapabilityNotIssued {
            ordinal: 1,
            issued_count: 1,
        },
    ];
    for variant in variants {
        let wire = serde_json::to_string(&variant).expect("typed cause serializes");
        let decoded: OperatorSelectionErrorEvidence =
            serde_json::from_str(&wire).expect("strict cause decode");
        assert_eq!(decoded, variant);
    }

    assert_ne!(
        OperatorSelectionErrorEvidence::DescriptorMismatch {
            ordinal: 1,
            expected: Some("second".to_owned()),
            observed: "foreign".to_owned(),
        },
        OperatorSelectionErrorEvidence::DescriptorMismatch {
            ordinal: 2,
            expected: Some("second".to_owned()),
            observed: "foreign".to_owned(),
        },
        "descriptor occurrence participates in the typed comparator"
    );
}

#[test]
fn exact_problem_error_roundtrips_without_classification_loss() {
    let error =
        CandidateValidationError::Realization(("employee-7".to_owned(), "Tuesday".to_owned()));
    let wire = serde_json::to_string(&error).expect("serializes exact operands");
    let decoded: CandidateValidationError<(String, String)> =
        serde_json::from_str(&wire).expect("strictly decodes exact operands");
    assert_eq!(decoded, error);
}

#[test]
fn operator_selection_terminals_roundtrip_typed_attribution_and_exact_work() {
    use constraint_solver_lns::{DeterministicRng, ReproducibleRng as _};
    type Terminal = ExactProposalTerminalEvidence<
        (),
        Vec<u64>,
        Vec<u64>,
        Vec<u64>,
        (),
        OperatorSelectionRejectionEvidence<u64, OperatorSelectionErrorEvidence>,
    >;
    let selected = SelectedOperatorEvidence {
        ordinal: 1,
        operator: "random-k".to_owned(),
        portfolio: vec!["conflicted-k".to_owned(), "random-k".to_owned()],
        selection_rng: Some(
            DeterministicRng::new(31)
                .fork("portfolio-selection")
                .evidence(),
        ),
    };
    let rejection = OperatorSelectionRejectionEvidence {
        arbitration: 2,
        cause: OperatorSelectionErrorEvidence::RunBindingMismatch {
            expected: 4,
            observed: 7,
        },
        selected,
    };
    let stopped = Terminal::OperatorSelectionRejected {
        progress: (),
        receipt: vec![2],
        remaining: vec![8],
        rejection: rejection.clone(),
    };
    let accounting = Terminal::OperatorSelectionAccountingRejected {
        progress: (),
        rejection,
        accounting: vec![8],
    };
    for terminal in [stopped, accounting] {
        let wire = serde_json::to_string(&terminal).expect("typed terminal serializes");
        let decoded: Terminal = serde_json::from_str(&wire).expect("strict terminal decode");
        assert_eq!(decoded, terminal);
    }
}

#[test]
fn exact_accounting_rejection_roundtrips_prior_and_invalid_reports() {
    type Report = PhaseWorkEvidence<u64, u64, String, String>;
    type PhaseError = PhaseAccountingErrorEvidence<u64, u64, String, String, String>;
    type Error = WorkAccountingErrorEvidence<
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
        Error,
        Vec<u64>,
    >;
    type Progress =
        ProposalProgressEvidence<String, String, String, String, String, String, String>;
    type Terminal =
        ExactProposalTerminalEvidence<Progress, Vec<Report>, Rejection, Vec<u64>, (), ()>;

    let completed = Report {
        allowance: 8,
        outcome: PhaseWorkOutcome::Executed {
            used: 2,
            disposition: ExecutionDisposition::Completed,
        },
    };
    let invalid = Report {
        allowance: 6,
        outcome: PhaseWorkOutcome::Executed {
            used: 9,
            disposition: ExecutionDisposition::Completed,
        },
    };
    let terminal = Terminal::AccountingRejected {
        progress: Progress::Unselected,
        rejection: Rejection::Realization {
            selection: completed,
            invalid,
            error: Error::Realization(PhaseError::InvalidUsed {
                allowance: 6,
                used: 9,
                cause: "unit overflow".to_owned(),
            }),
            remaining: vec![6, 5, 4, 3, 2, 1, 0],
        },
    };
    let wire = serde_json::to_string(&terminal).expect("serializes exact rejection");
    assert!(wire.contains("unit overflow"));
    let decoded: Terminal = serde_json::from_str(&wire).expect("strictly decodes exact rejection");
    assert_eq!(decoded, terminal);
}

#[test]
fn phase_receipt_retains_failure_and_protocol_operands() {
    let failed: PhaseWorkEvidence<u64, u64, String, String> = PhaseWorkEvidence {
        allowance: 9_u64,
        outcome: PhaseWorkOutcome::Executed {
            used: 4_u64,
            disposition: ExecutionDisposition::Failed("no feasible repair".to_owned()),
        },
    };
    let wire = serde_json::to_string(&failed).expect("serializes failure operands");
    assert!(wire.contains("no feasible repair"));

    let unavailable: PhaseWorkEvidence<u64, u64, String, String> = PhaseWorkEvidence {
        allowance: 3,
        outcome: PhaseWorkOutcome::Unavailable(PhaseUnavailableCause::ProtocolRejected(
            ProtocolRejection::InvalidChangedRelation,
        )),
    };
    let unavailable_wire = serde_json::to_string(&unavailable).expect("serializes protocol cause");
    assert!(unavailable_wire.contains("invalid_changed_relation"));

    let executed_unavailable: PhaseWorkEvidence<u64, u64, String, String> = PhaseWorkEvidence {
        allowance: 5,
        outcome: PhaseWorkOutcome::ExecutedUnavailable {
            used: 2,
            cause: PhaseUnavailableCause::PreconditionFailed("no member".to_owned()),
        },
    };
    let partial_wire =
        serde_json::to_string(&executed_unavailable).expect("serializes partial work");
    let decoded: PhaseWorkEvidence<u64, u64, String, String> =
        serde_json::from_str(&partial_wire).expect("strictly decodes partial work");
    assert_eq!(decoded, executed_unavailable);
}
