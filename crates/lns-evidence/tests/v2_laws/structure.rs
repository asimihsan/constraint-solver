// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;
use constraint_solver_lns_evidence::CandidateValidationError;

type TestTransaction =
    TransactionEvidence<String, String, String, u64, String, String, String, (), ()>;

fn rebuild(
    fixture: &Evidence,
    transactions: Vec<TestTransaction>,
    terminal: TerminalEvidence<String, String, String, String, String>,
) -> Result<Evidence, ValidationError> {
    Evidence::try_new(fixture.start().clone(), transactions, terminal)
}

#[test]
fn typed_occurrence_and_candidate_binding_mutants_are_rejected() {
    let fixture = evidence();

    let mut wrong_transaction_ordinal = fixture.transactions().to_vec();
    wrong_transaction_ordinal[1].transaction = TransactionOrdinal::new(3);
    assert!(matches!(
        rebuild(
            &fixture,
            wrong_transaction_ordinal,
            fixture.terminal().clone()
        ),
        Err(ValidationError::TransactionOrdinal { .. })
    ));

    let mut wrong_current_occurrence = fixture.transactions().to_vec();
    wrong_current_occurrence[1].current.ordinal = StateOrdinal::new(0);
    assert_eq!(
        rebuild(
            &fixture,
            wrong_current_occurrence,
            fixture.terminal().clone()
        ),
        Err(ValidationError::CurrentStateMismatch)
    );

    let mut wrong_candidate_action = fixture.transactions().to_vec();
    let TransactionOutcome::Decided { candidate, .. } = &mut wrong_candidate_action[0].outcome
    else {
        panic!("typed fixture begins with a decision")
    };
    candidate.action = ActionOrdinal::new(2);
    assert!(matches!(
        rebuild(&fixture, wrong_candidate_action, fixture.terminal().clone()),
        Err(ValidationError::CandidateActionMismatch { .. })
    ));

    let mut wrong_iteration = fixture.transactions().to_vec();
    let TransactionOutcome::Passed { iteration, .. } = &mut wrong_iteration[1].outcome else {
        panic!("typed fixture continues with a pass")
    };
    *iteration = IterationOrdinal::new(3);
    assert!(matches!(
        rebuild(&fixture, wrong_iteration, fixture.terminal().clone()),
        Err(ValidationError::IterationOrdinal { .. })
    ));

    let mut wrong_candidate_state = fixture.transactions().to_vec();
    let TransactionOutcome::Decided { state, .. } = &mut wrong_candidate_state[0].outcome else {
        panic!("typed fixture begins with a decision")
    };
    state.ordinal = StateOrdinal::new(4);
    assert!(matches!(
        rebuild(&fixture, wrong_candidate_state, fixture.terminal().clone()),
        Err(ValidationError::CandidateStateOrdinal { .. })
    ));
}

#[test]
fn typed_outcome_and_terminal_mutants_are_rejected() {
    let fixture = evidence();
    let mut wrong_terminal_cause = fixture.terminal().clone();
    wrong_terminal_cause.cause = TerminalCause::BudgetExhausted;
    assert_eq!(
        rebuild(
            &fixture,
            fixture.transactions().to_vec(),
            wrong_terminal_cause
        ),
        Err(ValidationError::TerminalCauseMismatch)
    );

    let mut wrong_acceptance = fixture.transactions().to_vec();
    let TransactionOutcome::Decided { outcome, .. } = &mut wrong_acceptance[0].outcome else {
        panic!("typed fixture begins with a decision")
    };
    *outcome = DecisionOutcome::AcceptedNonImproving;
    assert!(matches!(
        rebuild(&fixture, wrong_acceptance, fixture.terminal().clone()),
        Err(ValidationError::AcceptanceOutcomeMismatch { .. })
    ));

    let mut wrong_best_score = fixture.transactions().to_vec();
    let TransactionOutcome::Decided { best_score, .. } = &mut wrong_best_score[0].outcome else {
        panic!("typed fixture begins with a decision")
    };
    *best_score = score(5);
    assert_eq!(
        rebuild(&fixture, wrong_best_score, fixture.terminal().clone()),
        Err(ValidationError::BestScoreMismatch)
    );

    let mut wrong_current_score = fixture.transactions().to_vec();
    let TransactionOutcome::Decided { current_score, .. } = &mut wrong_current_score[0].outcome
    else {
        panic!("typed fixture begins with a decision")
    };
    *current_score = score(5);
    assert_eq!(
        rebuild(&fixture, wrong_current_score, fixture.terminal().clone()),
        Err(ValidationError::CurrentScoreMismatch)
    );

    let mut wrong_budget = fixture.terminal().clone();
    wrong_budget.budget_remaining = 7;
    assert!(matches!(
        rebuild(&fixture, fixture.transactions().to_vec(), wrong_budget),
        Err(ValidationError::BudgetMismatch { .. })
    ));

    let mut nonfinal_exhaustion = fixture.transactions().to_vec();
    nonfinal_exhaustion[0].outcome = TransactionOutcome::Exhausted {
        cause: ExhaustionCause::PhaseWorkExhausted,
    };
    assert_eq!(
        rebuild(&fixture, nonfinal_exhaustion, fixture.terminal().clone()),
        Err(ValidationError::NonFinalExhaustion)
    );
}

#[test]
fn typed_rng_and_stagnation_mutants_are_rejected() {
    let fixture = evidence();
    let mut wrong_rng_stream = fixture.terminal().clone();
    wrong_rng_stream.rng.seed = 8;
    assert_eq!(
        rebuild(&fixture, fixture.transactions().to_vec(), wrong_rng_stream),
        Err(ValidationError::RngStreamMismatch)
    );

    let mut regressed_rng_draws = fixture.terminal().clone();
    regressed_rng_draws.rng.draws = 1;
    assert!(matches!(
        rebuild(
            &fixture,
            fixture.transactions().to_vec(),
            regressed_rng_draws
        ),
        Err(ValidationError::RngDrawRegression { .. })
    ));

    let transactions = fixture.transactions()[..2].to_vec();
    let mut wrong_stagnation = fixture.terminal().clone();
    wrong_stagnation.transactions = 2;
    wrong_stagnation.cause = TerminalCause::Stagnated {
        remaining: 8,
        since_best: 9,
    };
    assert!(matches!(
        rebuild(&fixture, transactions, wrong_stagnation),
        Err(ValidationError::StagnationMismatch { .. })
    ));
}

#[test]
fn typed_invalid_submission_operands_must_match_terminal() {
    let fixture = evidence();
    let current = state(1, "next");
    let action = action(1, "shift");
    let candidate = candidate(1, 1, "failed-shift");
    let error = CandidateValidationError::Realization("state does not match evidence".to_owned());
    let mut transactions = fixture.transactions().to_vec();
    transactions[2].outcome = TransactionOutcome::Exhausted {
        cause: ExhaustionCause::InvalidCandidateSubmission {
            current: current.clone(),
            action: action.clone(),
            candidate: candidate.clone(),
            submitted_state: "bad".to_owned(),
            error: error.clone(),
        },
    };
    let mut terminal = fixture.terminal().clone();
    terminal.cause = TerminalCause::ContractViolation {
        current,
        action,
        candidate,
        submitted_state: "bad".to_owned(),
        error,
    };
    let valid = rebuild(&fixture, transactions.clone(), terminal.clone())
        .expect("matching typed operands are retained");
    assert_eq!(valid.transactions().len(), 3);

    let TerminalCause::ContractViolation {
        candidate: terminal_candidate,
        ..
    } = &mut terminal.cause
    else {
        panic!("typed contract terminal")
    };
    terminal_candidate.value = "wrong-candidate".to_owned();
    assert_eq!(
        rebuild(&fixture, transactions, terminal),
        Err(ValidationError::TerminalCauseMismatch)
    );
}

#[test]
fn raw_json_is_reserved_for_unrepresentable_malformed_rng_identity() {
    let mut malformed = serde_json::to_value(evidence()).expect("serializes");
    malformed["terminal"]["rng"]["stream_id"] = serde_json::json!("fork:invalid");
    assert_rejects(malformed, "stream ID");
}
