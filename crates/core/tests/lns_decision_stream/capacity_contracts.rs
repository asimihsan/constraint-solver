// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Whole-run evidence-capacity preflight contracts.

#![expect(
    clippy::field_scoped_visibility_modifiers,
    clippy::redundant_pub_crate,
    reason = "sibling objective contract fixtures share narrowly scoped helpers"
)]

use super::*;

#[path = "capacity_contracts/trial_observation_contracts.rs"]
mod trial_observation_contracts;

use constraint_solver_core::{
    EvaluationStatus, MultiLevelScore, NumericUnit, OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
    ObjectiveComponentDefinition, ObjectiveComponentIdentity, ObjectiveObservation,
    ObjectiveObservationContract, ObjectiveObservationSnapshot, ObjectiveParticipation,
    ObjectiveSemanticRef, ObjectiveSemanticVersion, ObjectiveSubjectId, ObjectiveSubjectKindId,
    ObjectiveSubjectRef, ScoreSchema, ScoreSchemaIdentity, ValidatedObjectiveObservationContract,
    lns::{
        EvaluatedObjectiveState, ObjectiveObservationCaptureError, ObjectiveStateEvaluator,
        run_lns_with_decision_and_objective_evidence,
    },
};

pub(super) fn objective_contract() -> ObjectiveObservationContract {
    ObjectiveObservationContract {
        schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
        score_schema: ScoreSchemaIdentity {
            name: "constraint-solver:test-normalized-score".into(),
            version: 1,
            levels: vec!["hard".into(), "soft".into()],
        },
        components: ["hard", "soft"]
            .into_iter()
            .map(|id| ObjectiveComponentDefinition {
                identity: ObjectiveComponentIdentity {
                    id: id.into(),
                    semantic_version: ObjectiveSemanticVersion(1),
                    semantic_ref: ObjectiveSemanticRef::new(format!("semantics:{id}")),
                    numeric_unit: NumericUnit::from("points"),
                },
                participation: ObjectiveParticipation::ScoreLevel(id.into()),
            })
            .collect(),
        ownership: Vec::new(),
    }
}

pub(super) fn objective_context(run_id: &str) -> LnsDecisionEvidenceContext {
    LnsDecisionEvidenceContext::new(run_id, "config:objective-runtime")
        .expect("context")
        .with_objective_observation_contract(objective_contract())
        .expect("objective contract")
}

pub(super) struct ScriptedEvaluator {
    pub(super) calls: usize,
    fail_at: Option<usize>,
    mismatch_at: Option<usize>,
    subject_mismatch_at: Option<usize>,
}

impl ScriptedEvaluator {
    pub(super) const fn valid() -> Self {
        Self {
            calls: 0,
            fail_at: None,
            mismatch_at: None,
            subject_mismatch_at: None,
        }
    }

    pub(super) const fn failing_at(call: usize) -> Self {
        Self {
            calls: 0,
            fail_at: Some(call),
            mismatch_at: None,
            subject_mismatch_at: None,
        }
    }
}

pub(super) fn objective_score(hard: i64) -> constraint_solver_core::EvaluatedScore {
    MultiLevelScore::from_values(
        ScoreSchema::new(
            "constraint-solver:test-normalized-score",
            1,
            ["hard", "soft"],
        )
        .expect("schema"),
        [hard, 0],
    )
    .expect("score")
    .evaluated(EvaluationStatus::ModelFeasible)
}

impl ObjectiveStateEvaluator<MultiRepairProblem> for ScriptedEvaluator {
    fn evaluate(
        &mut self,
        problem: &MultiRepairProblem,
        contract: &ValidatedObjectiveObservationContract,
    ) -> Result<EvaluatedObjectiveState, ObjectiveObservationCaptureError> {
        self.calls += 1;
        if self.fail_at == Some(self.calls) {
            return Err(ObjectiveObservationCaptureError::evaluation_failed(
                "scripted capture failure",
            ));
        }
        let hard = problem.focus.abs();
        let score = objective_score(hard);
        let observed_hard = if self.mismatch_at == Some(self.calls) {
            hard.saturating_add(1)
        } else {
            hard
        };
        Ok(EvaluatedObjectiveState {
            score,
            snapshot: ObjectiveObservationSnapshot {
                schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
                contract_digest: contract.digest().clone(),
                observations: vec![
                    ObjectiveObservation {
                        component_id: "hard".into(),
                        normalized_value: observed_hard,
                        subjects: if self.subject_mismatch_at == Some(self.calls) {
                            vec![ObjectiveSubjectRef {
                                kind_id: ObjectiveSubjectKindId::from("entity"),
                                subject_id: ObjectiveSubjectId::from("entity:changed"),
                            }]
                        } else {
                            Vec::new()
                        },
                    },
                    ObjectiveObservation {
                        component_id: "soft".into(),
                        normalized_value: 0,
                        subjects: Vec::new(),
                    },
                ],
            },
        })
    }
}

struct OverflowBoundSelector {
    proposal_bound: u64,
    select_calls: usize,
}

impl constraint_solver_core::NeighborhoodSelector<MultiRepairProblem> for OverflowBoundSelector {
    fn select(
        &mut self,
        _problem: &MultiRepairProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<constraint_solver_core::Neighborhood> {
        self.select_calls += 1;
        None
    }
}

impl constraint_solver_core::DecisionEvidenceBoundedSelector<MultiRepairProblem>
    for OverflowBoundSelector
{
    fn decision_evidence_proposal_bound(
        &self,
        _options: &LnsOptions,
    ) -> Result<
        constraint_solver_core::ProposalRealizationBound,
        constraint_solver_core::ProposalRealizationBoundError,
    > {
        Ok(constraint_solver_core::ProposalRealizationBound {
            max_realized_proposals: self.proposal_bound,
            max_operator_visits: self.proposal_bound,
        })
    }
}

#[test]
fn score_only_frontdoor_rejects_enabled_objective_capture_before_capacity_or_side_effects() {
    let (mut problem, _selector, backend, options) = fixture();
    let mut selector = OverflowBoundSelector {
        proposal_bound: u64::MAX,
        select_calls: 0,
    };
    let context = LnsDecisionEvidenceContext::new("run:objective", "config:objective")
        .expect("base context")
        .with_objective_observation_contract(objective_contract())
        .expect("objective contract");
    let mut observer = RecordingObserver::default();

    let error = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        context,
        &mut observer,
    )
    .expect_err("score-only frontdoor must reject enabled capture");

    assert_eq!(
        error,
        constraint_solver_core::LnsRunError::ObjectiveEvaluatorRequired
    );
    assert_eq!(problem.domain_observation_calls(), 0);
    assert_eq!(problem.applied_values, Vec::<i64>::new());
    assert_eq!(selector.select_calls, 0);
    assert_eq!(observer.events(), []);
}

#[test]
fn invalid_run_start_ledger_fails_before_search_side_effects() {
    let (mut problem, _selector, backend, options) = fixture();
    let mut selector = OverflowBoundSelector {
        proposal_bound: 0,
        select_calls: 0,
    };
    let mut evaluator = ScriptedEvaluator {
        calls: 0,
        fail_at: None,
        mismatch_at: Some(1),
        subject_mismatch_at: None,
    };
    let mut observer = RecordingObserver::default();
    let error = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        objective_context("run:invalid-start"),
        &mut evaluator,
        &mut observer,
    )
    .expect_err("mismatched run-start ledger");

    assert!(matches!(
        error,
        constraint_solver_core::LnsRunError::ObjectiveObservation(
            constraint_solver_core::ObjectiveObservationValidationError::ScoreMismatch
        )
    ));
    assert_eq!(evaluator.calls, 1);
    assert_eq!(problem.domain_observation_calls(), 0);
    assert_eq!(problem.applied_values, Vec::<i64>::new());
    assert_eq!(selector.select_calls, 0);
    assert_eq!(observer.events(), []);
}

#[test]
fn invalid_trial_capture_rolls_back_before_returning_error() {
    let (mut problem, mut selector, backend, options) = fixture();
    let mut evaluator = ScriptedEvaluator {
        calls: 0,
        fail_at: Some(2),
        mismatch_at: None,
        subject_mismatch_at: None,
    };
    let error = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        objective_context("run:invalid-trial"),
        &mut evaluator,
        &mut RecordingObserver::default(),
    )
    .expect_err("trial capture failure");

    assert!(matches!(
        error,
        constraint_solver_core::LnsRunError::ObjectiveCapture(
            ObjectiveObservationCaptureError::EvaluationFailed { .. }
        )
    ));
    assert_eq!(evaluator.calls, 2);
    assert_eq!(problem.focus, 10);
    assert_eq!(problem.applied_values, vec![5]);
    assert_eq!(problem.undo_values, vec![5]);
}

#[test]
fn selected_commit_capture_failure_rolls_back_before_state_installation() {
    let (mut problem, mut selector, backend, options) = fixture();
    let mut evaluator = ScriptedEvaluator {
        calls: 0,
        fail_at: Some(4),
        mismatch_at: None,
        subject_mismatch_at: None,
    };
    let error = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        objective_context("run:selected-capture-error"),
        &mut evaluator,
        &mut RecordingObserver::default(),
    )
    .expect_err("selected commit capture failure");

    assert!(matches!(
        error,
        constraint_solver_core::LnsRunError::SelectedCommitCapture(
            constraint_solver_core::SelectedCommitCaptureError::Capture { .. }
        )
    ));
    assert_eq!(evaluator.calls, 4);
    assert_eq!(problem.focus, 10);
    assert_eq!(problem.applied_values.len(), 3);
    assert_eq!(problem.undo_values, problem.applied_values);
}

#[test]
fn selected_commit_same_score_different_snapshot_rolls_back() {
    let (mut problem, mut selector, backend, options) = fixture();
    let mut evaluator = ScriptedEvaluator {
        calls: 0,
        fail_at: None,
        mismatch_at: None,
        subject_mismatch_at: Some(4),
    };
    let mut observer = CanonicalRecordingObserver::default();
    let error = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        objective_context("run:selected-snapshot-mismatch"),
        &mut evaluator,
        &mut observer,
    )
    .expect_err("selected commit snapshot mismatch");

    assert_eq!(
        error,
        constraint_solver_core::LnsRunError::SelectedCommitCapture(
            constraint_solver_core::SelectedCommitCaptureError::SnapshotMismatch
        )
    );
    assert_eq!(problem.focus, 10);
    assert_eq!(problem.applied_values.len(), 3);
    assert_eq!(problem.undo_values, problem.applied_values);
    assert_finalized_without_applied(&observer);
}

struct SelectedStatusMismatch(ScriptedEvaluator);

impl ObjectiveStateEvaluator<MultiRepairProblem> for SelectedStatusMismatch {
    fn evaluate(
        &mut self,
        problem: &MultiRepairProblem,
        contract: &ValidatedObjectiveObservationContract,
    ) -> Result<EvaluatedObjectiveState, ObjectiveObservationCaptureError> {
        let mut evaluated = self.0.evaluate(problem, contract)?;
        if self.0.calls == 4 {
            evaluated.score.status = EvaluationStatus::ModelInfeasible;
            let _validated = contract
                .validate_snapshot(&evaluated.snapshot, &evaluated.score)
                .map_err(|error| {
                    ObjectiveObservationCaptureError::evaluation_failed(format!(
                        "selected status mismatch must still be a valid ledger: {error}"
                    ))
                })?;
        }
        Ok(evaluated)
    }
}

#[test]
fn selected_commit_valid_ledger_with_different_status_rolls_back() {
    let (mut problem, mut selector, backend, options) = fixture();
    let mut evaluator = SelectedStatusMismatch(ScriptedEvaluator::valid());
    let mut observer = CanonicalRecordingObserver::default();
    let error = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        objective_context("run:selected-status-mismatch"),
        &mut evaluator,
        &mut observer,
    )
    .expect_err("selected score status mismatch");

    assert_eq!(
        error,
        constraint_solver_core::LnsRunError::SelectedCommitCapture(
            constraint_solver_core::SelectedCommitCaptureError::ScoreMismatch
        )
    );
    assert_eq!(evaluator.0.calls, 4);
    assert_eq!(problem.focus, 10);
    assert_eq!(problem.applied_values.len(), 3);
    assert_eq!(problem.undo_values, problem.applied_values);
    assert_finalized_without_applied(&observer);
}

fn assert_finalized_without_applied(observer: &CanonicalRecordingObserver) {
    use constraint_solver_core::LnsDecisionEvent;

    assert!(
        observer.events.iter().any(|event| matches!(
            event,
            LnsDecisionEvent::ProposalDecision(proposal)
                if proposal.disposition == LnsProposalDisposition::SelectedApplied
        )),
        "selection decision must precede failed selected capture"
    );
    assert!(
        !observer
            .events
            .iter()
            .any(|event| matches!(event, LnsDecisionEvent::AppliedStateTransition(_))),
        "failed selected capture cannot publish an applied state transition"
    );
}

#[test]
fn enabled_capture_uses_only_authoritative_seams_and_reuses_lifecycle_state() {
    let (mut plain_problem, mut plain_selector, plain_backend, options) = fixture();
    let plain = run_lns_with_decision_evidence(
        &mut plain_problem,
        &mut plain_selector,
        &plain_backend,
        options.clone(),
        LnsDecisionEvidenceContext::new("run:plain-count", "config:plain").expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("plain run");
    let plain_score_calls = plain_problem.domain_observation_calls();

    let (mut problem, mut selector, backend, _) = fixture();
    let mut evaluator = ScriptedEvaluator::valid();
    let report = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        objective_context("run:captured-count"),
        &mut evaluator,
        &mut RecordingObserver::default(),
    )
    .expect("objective-aware run");

    assert_eq!(
        evaluator.calls, 4,
        "run start, two candidate trials, and selected-commit verification"
    );
    assert_eq!(
        plain_score_calls - (problem.domain_observation_calls() + evaluator.calls),
        3,
        "four saved lifecycle/archive observations pay for one required pool rollback baseline"
    );
    assert_eq!(
        problem.fingerprint_observation_calls(),
        plain_problem.fingerprint_observation_calls() + 1,
        "the extra observation captures one domain rollback baseline for the whole pool"
    );
    assert_eq!(problem.focus, plain_problem.focus);
    assert_eq!(report.best_score, plain.best_score);
    assert_eq!(report.iterations[0].candidate_evaluations.len(), 2);
}
