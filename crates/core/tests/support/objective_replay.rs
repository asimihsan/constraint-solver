// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Shared native and Firefox witness for objective-backed trial replay.

#![expect(
    clippy::expect_used,
    unreachable_pub,
    reason = "shared test front doors fail on absent fixture evidence"
)]

use constraint_solver_core::{
    EvaluatedObjectiveState, EvaluationStatus, LnsDecisionEvent, LnsLifecycleEvent,
    LnsLifecycleObserver, LnsOptions, LnsProposalDisposition, LnsReport, LnsRunError,
    ObjectiveObservationCaptureError, ObjectiveStateEvaluator, ObjectiveSubjectRef,
    ProposalApplicationRole, SelectedCommitCaptureError, ValidatedObjectiveObservationContract,
    run_lns_with_decision_and_objective_evidence,
};

use crate::lns_multi_repair_support::{
    BatchBackend, CandidateSpec, MultiRepairProblem, NamedSelector,
};

#[path = "lns_trial_refusals.rs"]
mod refusal_support;
use refusal_support::{RefusalEvaluator, objective_context, refusal_cause};

#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
enum Replay {
    Equal,
    StatusMismatch,
    SnapshotMismatch,
}

struct Evaluator {
    replay: Replay,
    inner: RefusalEvaluator,
}

impl ObjectiveStateEvaluator<MultiRepairProblem> for Evaluator {
    fn evaluate(
        &mut self,
        problem: &MultiRepairProblem,
        contract: &ValidatedObjectiveObservationContract,
    ) -> Result<EvaluatedObjectiveState, ObjectiveObservationCaptureError> {
        let mut evaluated = self.inner.evaluate(problem, contract)?;
        if problem
            .application_callbacks()
            .last()
            .is_some_and(|(role, _)| *role == ProposalApplicationRole::LnsSelected)
        {
            match self.replay {
                Replay::Equal => {}
                Replay::StatusMismatch => {
                    evaluated.score.status = EvaluationStatus::ModelInfeasible;
                }
                Replay::SnapshotMismatch => {
                    evaluated.snapshot.observations[0]
                        .subjects
                        .push(ObjectiveSubjectRef {
                            kind_id: "entity".into(),
                            subject_id: "entity:replay".into(),
                        });
                }
            }
            let _validated = contract
                .validate_snapshot(&evaluated.snapshot, &evaluated.score)
                .map_err(|error| {
                    ObjectiveObservationCaptureError::evaluation_failed(format!(
                        "replay control must remain a valid ledger: {error}"
                    ))
                })?;
        }
        Ok(evaluated)
    }
}

#[derive(Default)]
struct Observer(Vec<LnsDecisionEvent>);

impl LnsLifecycleObserver for Observer {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}

    fn on_canonical_decision_event(&mut self, event: &LnsDecisionEvent) {
        self.0.push(event.clone());
    }
}

#[derive(Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
enum Stage<'event> {
    Rollback(&'event str),
    Decision(&'event str, LnsProposalDisposition),
    Applied(&'event str),
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the witness isolates reversible trial and selected transition events"
)]
fn trial_stage(event: &LnsDecisionEvent) -> Option<Stage<'_>> {
    match event {
        LnsDecisionEvent::TrialRollbackTransition(rollback) => {
            Some(Stage::Rollback(rollback.proposal.candidate_id.as_str()))
        }
        LnsDecisionEvent::ProposalDecision(proposal) => {
            assert_proposal(proposal);
            Some(Stage::Decision(
                proposal.identity.candidate_id.as_str(),
                proposal.disposition,
            ))
        }
        LnsDecisionEvent::AppliedStateTransition(applied) => Some(Stage::Applied(
            applied.selected_proposal.candidate_id.as_str(),
        )),
        _ => None,
    }
}

fn assert_proposal(proposal: &constraint_solver_core::LnsProposalDecisionEvent) {
    if proposal.disposition == LnsProposalDisposition::EvaluationRefused {
        let refusal = proposal.evaluation.refusal().expect("typed refusal");
        let cause = refusal_cause(8);
        let expected = serde_json::to_value(evidence_sink::Diagnostic::of((), &cause))
            .expect("complete original cause");
        assert_eq!(
            serde_json::to_value(refusal).expect("refusal evidence"),
            expected,
            "a verified refusal must retain the complete evaluator cause"
        );
        assert!(
            proposal.evaluation.measured().is_none(),
            "a verified refusal has no measured objective ledger"
        );
    } else {
        assert_eq!(
            proposal.objective_bindings().len(),
            3,
            "measured proposal must retain all roles"
        );
    }
}

fn assert_replay_result(
    replay: Replay,
    problem: &MultiRepairProblem,
    result: Result<LnsReport, LnsRunError>,
) {
    match replay {
        Replay::Equal => {
            let report = result.expect("matching objective capture must commit");
            assert_eq!(
                report.accepted_count, 1,
                "only the measured sibling commits"
            );
            assert_eq!(
                report.best_score.score.values(),
                [4, 0],
                "the selected score is authoritative"
            );
            report
                .decision_stream
                .expect("stream")
                .validate()
                .expect("valid stream");
            assert_eq!(problem.focus, 4, "equal replay remains installed");
            assert_eq!(
                problem.undo_values,
                [8, 4],
                "only reversible trials are undone"
            );
        }
        Replay::StatusMismatch | Replay::SnapshotMismatch => {
            let expected = if matches!(replay, Replay::StatusMismatch) {
                SelectedCommitCaptureError::ScoreMismatch
            } else {
                SelectedCommitCaptureError::SnapshotMismatch
            };
            assert_eq!(
                result.expect_err("changed verified pair must undo selected apply"),
                LnsRunError::SelectedCommitCapture(expected),
                "an otherwise valid changed capture must report the precise mismatch"
            );
            assert_eq!(
                problem.focus, 10,
                "a failed replay restores the current state"
            );
            assert_eq!(
                problem.undo_values,
                [8, 4, 4],
                "failed selected replay is also undone"
            );
        }
    }
}

fn run_case(replay: Replay) {
    let mut problem = MultiRepairProblem::new(10)
        .with_fingerprints()
        .with_application_recorder();
    let mut evaluator = Evaluator {
        replay,
        inner: RefusalEvaluator {
            refuse_values: vec![8],
            ..RefusalEvaluator::default()
        },
    };
    let mut observer = Observer::default();
    let result = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut NamedSelector::new(vec!["pool"]),
        &BatchBackend::new(vec![(
            "pool",
            vec![
                CandidateSpec::new("refused", 8, 0),
                CandidateSpec::new("selected", 4, 1),
            ],
        )]),
        LnsOptions::synthetic(73, 1),
        objective_context("run:objective-replay-cross-target"),
        &mut evaluator,
        &mut observer,
    );
    assert_replay_result(replay, &problem, result);
    assert_eq!(
        problem.applied_values,
        [8, 4, 4],
        "each trial and selected replay runs once"
    );
    assert_eq!(
        evaluator.inner.observed_values,
        [10, 8, 10, 4, 4],
        "refusal verifies the restored state"
    );
    let [
        _,
        (trial_role, trial_origin),
        (selected_role, selected_origin),
    ]: &[_; 3] = problem
        .application_callbacks()
        .try_into()
        .expect("expected two trial applies and one selected replay");
    assert_eq!(
        *trial_role,
        ProposalApplicationRole::LnsTrial,
        "measured role"
    );
    assert_eq!(
        *selected_role,
        ProposalApplicationRole::LnsSelected,
        "selected role"
    );
    assert_eq!(
        trial_origin, selected_origin,
        "selected replay keeps the measured origin"
    );
    let stages = observer
        .0
        .iter()
        .filter_map(trial_stage)
        .collect::<Vec<_>>();
    let mut expected = vec![
        Stage::Rollback("refused"),
        Stage::Decision("refused", LnsProposalDisposition::EvaluationRefused),
        Stage::Rollback("selected"),
        Stage::Decision("selected", LnsProposalDisposition::SelectedApplied),
    ];
    if matches!(replay, Replay::Equal) {
        expected.push(Stage::Applied("selected"));
    }
    assert_eq!(
        stages, expected,
        "rollback and decisions precede any applied transition"
    );
    let receipt = serde_json::to_string(&(replay, stages)).expect("serialize typed replay receipt");
    retain_receipt(&receipt);
}

#[cfg(target_arch = "wasm32")]
fn retain_receipt(receipt: &str) {
    wasm_bindgen_test::console_log!("OBJECTIVE_REPLAY {receipt}");
}

#[cfg(not(target_arch = "wasm32"))]
#[expect(
    clippy::print_stdout,
    reason = "the diagnostic run retains the typed replay receipt"
)]
fn retain_receipt(receipt: &str) {
    println!("OBJECTIVE_REPLAY {receipt}");
}

/// Drives the same objective refusal and selected replay law on both targets.
pub fn verify() {
    for replay in [
        Replay::Equal,
        Replay::StatusMismatch,
        Replay::SnapshotMismatch,
    ] {
        run_case(replay);
    }
}
