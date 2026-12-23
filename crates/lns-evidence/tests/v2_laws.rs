// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Structural and wire laws for the readable LNS v2 evidence surface.

#![allow(clippy::expect_used, reason = "law scaffolding fails loudly")]

use constraint_solver_lns::{
    AcceptancePolicy, DeterministicRng, FeasibilityFirstScore, ReproducibleRng as _, RngEvidence,
    ViolationCount,
};
use constraint_solver_lns_evidence::{
    AcceptancePolicyEvidence, ActionEvidence, ActionOrdinal, AttemptedCandidateEvidence,
    CandidateEvidence, CandidateOrdinal, DecisionOutcome, EngineEvent, EventRecorder,
    EvidenceHistoryLength, ExhaustionCause, IterationOrdinal, PassCause, RemainingSnapshots,
    RunEvidenceV2, RunOrdinal, RunStartEvidence, StateEvidence, StateOrdinal, TerminalCause,
    TerminalEventEvidence, TerminalEvidence, TransactionEvidence, TransactionOrdinal,
    TransactionOutcome, UnavailableActionEvidence, UnavailableCause, ValidationError,
    WorkIntegrity, WorkValidationError, WorkValidationPolicy, analyze_run, analyze_run_with_work,
};
use core::convert::Infallible;

type Score = FeasibilityFirstScore<u64>;
type Evidence =
    RunEvidenceV2<String, Vec<String>, String, String, String, u64, String, String, String, (), ()>;
type Recorder =
    EventRecorder<String, Vec<String>, String, String, String, u64, String, String, String, (), ()>;

#[path = "v2_laws/portfolio.rs"]
mod portfolio;
#[path = "v2_laws/recorder.rs"]
mod recorder;
#[path = "v2_laws/structure.rs"]
mod structure;

#[derive(Clone, Copy, Debug)]
struct StructuralPolicy;

impl WorkValidationPolicy<String, String, String, u64, String, String, String, (), ()>
    for StructuralPolicy
{
    type State = ();
    type Error = Infallible;

    fn start(&self, _work: &String) -> Result<Self::State, Self::Error> {
        Ok(())
    }

    fn transaction(
        &self,
        _state: &mut Self::State,
        _transaction: &TransactionEvidence<
            String,
            String,
            String,
            u64,
            String,
            String,
            String,
            (),
            (),
        >,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    fn terminal(
        &self,
        _state: &Self::State,
        _terminal: &TerminalEvidence<String, String, String, String, String>,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
}

fn decode(
    value: serde_json::Value,
) -> Result<Result<Evidence, WorkValidationError<Infallible>>, serde_json::Error> {
    let wire = serde_json::to_vec(&value)?;
    let mut deserializer = serde_json::Deserializer::from_slice(&wire);
    Evidence::deserialize_with_work(&mut deserializer, &StructuralPolicy)
}

fn assert_rejects(value: serde_json::Value, expected: &str) {
    let message = match decode(value) {
        Err(error) => error.to_string(),
        Ok(Err(error)) => format!("{error:?}"),
        Ok(Ok(_)) => "accepted malformed evidence".to_owned(),
    };
    assert!(
        message.contains(expected),
        "expected rejection containing {expected:?}, observed {message:?}"
    );
}

fn score(value: u64) -> Score {
    FeasibilityFirstScore::new(ViolationCount::new(0), value)
}

fn infeasible_score(violations: u32, value: u64) -> Score {
    FeasibilityFirstScore::new(ViolationCount::new(violations), value)
}

fn state(ordinal: u64, key: &str) -> StateEvidence<String> {
    StateEvidence {
        ordinal: StateOrdinal::new(ordinal),
        key: key.to_owned(),
    }
}

fn action(ordinal: u64, value: &str) -> ActionEvidence<String> {
    ActionEvidence {
        ordinal: ActionOrdinal::new(ordinal),
        value: value.to_owned(),
    }
}

fn candidate(action_ordinal: u64, ordinal: u64, value: &str) -> CandidateEvidence<String> {
    CandidateEvidence {
        action: ActionOrdinal::new(action_ordinal),
        ordinal: CandidateOrdinal::new(ordinal),
        value: value.to_owned(),
    }
}

fn rng_at(draws: u64) -> RngEvidence {
    let mut rng = DeterministicRng::new(7);
    for _ in 0..draws {
        let _draw = rng.next_bool();
    }
    rng.evidence()
}

fn evidence() -> Evidence {
    let initial = state(0, "initial");
    let next = state(1, "next");
    Evidence::try_new(
        RunStartEvidence {
            run: RunOrdinal::new(4),
            configuration: "test-release".to_owned(),
            inventory: vec!["shift".to_owned(), "repair".to_owned()],
            initial: initial.clone(),
            initial_score: score(10),
            budget_iterations: 10,
            acceptance: AcceptancePolicyEvidence::Greedy,
            rng: rng_at(2),
            phase_work: "start-work".to_owned(),
        },
        vec![
            TransactionEvidence {
                transaction: TransactionOrdinal::new(0),
                current: initial,
                unavailable: vec![UnavailableActionEvidence {
                    action: action(2, "repair"),
                    cause: UnavailableCause::Inapplicable,
                }],
                selected_operator: None,
                outcome: TransactionOutcome::Decided {
                    iteration: IterationOrdinal::new(0),
                    action: action(1, "shift"),
                    candidate: candidate(1, 0, "generated-shift"),
                    candidate_facts: (),
                    evaluation: (),
                    state: next.clone(),
                    candidate_score: score(4),
                    current: next.clone(),
                    current_score: score(4),
                    best_score: score(4),
                    outcome: DecisionOutcome::NewBest,
                },
                phase_work: "decided-work".to_owned(),
            },
            TransactionEvidence {
                transaction: TransactionOrdinal::new(1),
                current: next.clone(),
                unavailable: Vec::new(),
                selected_operator: None,
                outcome: TransactionOutcome::Passed {
                    iteration: IterationOrdinal::new(1),
                    attempted: Some(AttemptedCandidateEvidence {
                        action: action(1, "shift"),
                        candidate: candidate(1, 1, "failed-shift"),
                    }),
                    cause: PassCause::PhaseFailed,
                    final_validation_failure: None,
                },
                phase_work: "failed-work".to_owned(),
            },
            TransactionEvidence {
                transaction: TransactionOrdinal::new(2),
                current: next.clone(),
                unavailable: Vec::new(),
                selected_operator: None,
                outcome: TransactionOutcome::Exhausted {
                    cause: ExhaustionCause::PhaseWorkExhausted,
                },
                phase_work: "exhausted-work".to_owned(),
            },
        ],
        TerminalEvidence {
            cause: TerminalCause::PhaseWorkExhausted { remaining: 8 },
            iterations: 2,
            transactions: 3,
            current: next,
            budget_remaining: 8,
            rng: rng_at(5),
            phase_work: "terminal-work".to_owned(),
        },
    )
    .expect("fixture is structurally valid")
}

#[test]
fn readable_record_roundtrips_and_analyzes_transactions() {
    let record = evidence();
    record.validate().expect("fixture is structurally valid");
    let wire = serde_json::to_string_pretty(&record).expect("serializes readable JSON");
    assert!(wire.contains("test-release"));
    assert!(wire.contains("repair"));
    assert!(wire.contains("initial"));
    assert!(wire.contains("shift"));
    assert!(wire.contains("generated-shift"));
    let decoded = decode(serde_json::from_str(&wire).expect("wire JSON"))
        .expect("JSON decodes")
        .expect("roundtrips");
    assert_eq!(decoded, record);

    let analysis = analyze_run(&decoded).expect("analyzes after validation");
    assert_eq!(analysis.counts().new_best, 1);
    assert_eq!(analysis.counts().passed, 1);
    assert_eq!(analysis.counts().exhausted, 1);
}

#[test]
fn analysis_reports_counts_action_observations_and_validation_strength() {
    let record = evidence();
    let structural = analyze_run(&record).expect("ordinary validation succeeds");
    assert_eq!(
        structural.work_integrity(),
        WorkIntegrity::StructurallyPresent
    );
    assert_eq!(structural.counts().transactions, 3);
    assert_eq!(structural.counts().charged_iterations, 2);
    assert_eq!(structural.counts().attempted_candidates, 2);
    assert_eq!(structural.counts().evaluated_candidates, 1);
    assert_eq!(structural.counts().accepted, 1);
    assert_eq!(structural.counts().passed, 1);
    assert_eq!(structural.counts().exhausted, 1);
    assert_eq!(structural.actions().len(), 2);
    assert_eq!(structural.actions()[0].action.value, "repair");
    assert_eq!(structural.actions()[0].unavailable, 1);
    assert_eq!(structural.actions()[0].unavailable_inapplicable, 1);
    assert_eq!(structural.actions()[1].action.value, "shift");
    assert_eq!(structural.actions()[1].selected, 2);
    assert_eq!(structural.actions()[1].candidate_producing, 2);

    let replayed = analyze_run_with_work(&record, &StructuralPolicy)
        .expect("the caller policy accepts this work projection");
    assert_eq!(replayed.work_integrity(), WorkIntegrity::Replayed);
    assert_eq!(
        replayed.work().remaining(),
        &RemainingSnapshots::Unavailable
    );
}

#[test]
fn infeasible_best_cannot_claim_feasibility_at_start_or_after_work() {
    let fixture = evidence();
    let mut start = fixture.start().clone();
    start.initial_score = infeasible_score(2, 10);
    let mut start_terminal = fixture.terminal().clone();
    start_terminal.cause = TerminalCause::FeasibilityReached { remaining: 10 };
    start_terminal.iterations = 0;
    start_terminal.transactions = 0;
    start_terminal.current = start.initial.clone();
    start_terminal.budget_remaining = 10;
    assert_eq!(
        Evidence::try_new(start.clone(), Vec::new(), start_terminal),
        Err(ValidationError::FeasibilityMismatch)
    );

    let mut transactions = fixture.transactions()[..2].to_vec();
    let TransactionOutcome::Decided {
        candidate_score,
        current_score,
        best_score,
        ..
    } = &mut transactions[0].outcome
    else {
        panic!("the typed fixture starts with one decision");
    };
    *candidate_score = infeasible_score(1, 4);
    *current_score = infeasible_score(1, 4);
    *best_score = infeasible_score(1, 4);
    let mut post_work_terminal = fixture.terminal().clone();
    post_work_terminal.cause = TerminalCause::FeasibilityReached { remaining: 8 };
    post_work_terminal.transactions = 2;
    assert_eq!(
        Evidence::try_new(start, transactions, post_work_terminal),
        Err(ValidationError::FeasibilityMismatch)
    );
}

#[test]
fn repeated_unavailable_observations_remain_ordered() {
    let fixture = evidence();
    let mut transactions = fixture.transactions().to_vec();
    let unavailable = transactions[0].unavailable[0].clone();
    transactions[0].unavailable.push(unavailable);
    let repeated = Evidence::try_new(
        fixture.start().clone(),
        transactions,
        fixture.terminal().clone(),
    )
    .expect("repeat observations stay ordered");
    assert_eq!(repeated.transactions()[0].unavailable.len(), 2);
    assert_eq!(
        repeated.transactions()[0].unavailable[0],
        repeated.transactions()[0].unavailable[1]
    );
}

#[test]
fn serde_rejects_missing_and_unknown_fields() {
    let value = serde_json::to_value(evidence()).expect("serializes");
    let mut unknown = value.clone();
    unknown.as_object_mut().expect("record object").insert(
        "unexpected_field".to_owned(),
        serde_json::json!("forbidden"),
    );
    decode(unknown).unwrap_err();

    let mut missing = value.as_object().expect("record object").clone();
    missing.remove("terminal");
    decode(serde_json::Value::Object(missing)).unwrap_err();

    let v1_shaped = serde_json::json!({
        "version": 1_u8,
        "configuration": "test-release",
        "transactions": [],
    });
    decode(v1_shaped).unwrap_err();

    let mut unknown_acceptance = serde_json::to_value(evidence()).expect("serializes");
    unknown_acceptance["start"]["acceptance"] = serde_json::json!({
        "kind": "LateAcceptance",
        "data": {"history": 5_u64, "typo": true}
    });
    assert_rejects(unknown_acceptance, "unknown field");

    let mut oversized_acceptance = serde_json::to_value(evidence()).expect("serializes");
    oversized_acceptance["start"]["acceptance"] = serde_json::json!({
        "kind": "LateAcceptance",
        "data": {"history": EvidenceHistoryLength::MAX + 1}
    });
    assert_rejects(oversized_acceptance, "resource guard");
}

#[test]
fn evidence_policy_conversion_rejects_kernel_history_above_resource_guard() {
    let history = std::num::NonZeroUsize::new(EvidenceHistoryLength::MAX + 1)
        .expect("maximum plus one remains nonzero");
    let error = AcceptancePolicyEvidence::try_from(&AcceptancePolicy::late_acceptance(history))
        .expect_err("evidence must not retain a policy it cannot decode safely");
    assert_eq!(
        error,
        constraint_solver_lns_evidence::InvalidEvidenceHistoryLength::AboveMaximum {
            value: EvidenceHistoryLength::MAX + 1,
            maximum: EvidenceHistoryLength::MAX,
        }
    );
}
