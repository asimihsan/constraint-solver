// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Applied unmeasured trials preserve their causes and recover only after rollback.

#![expect(
    clippy::expect_used,
    reason = "integration controls identify exact fixture failures"
)]

#[path = "lns_trial_refusals/fatal.rs"]
mod fatal;
#[expect(
    dead_code,
    reason = "shared fixtures serve several integration targets"
)]
#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;
#[path = "lns_trial_refusals/observability.rs"]
mod observability;
#[path = "lns_trial_refusals/pre_lns.rs"]
mod pre_lns;
#[path = "support/lns_trial_refusals.rs"]
mod refusal_support;

use constraint_solver_core::{
    LnsArchiveOptions, LnsDecisionEvent, LnsLifecycleEvent, LnsLifecycleObserver, LnsOptions,
    LnsProposalDisposition, LnsReport, LnsRunError, RepairCandidateEvaluationOutcome,
    TrialMeasurement, run_lns_with_decision_and_objective_evidence,
};
use lns_multi_repair_support::{BatchBackend, CandidateSpec, MultiRepairProblem, NamedSelector};
use refusal_support::{RefusalEvaluator, objective_context, refusal_cause};

#[derive(Default)]
struct RefusalObserver {
    lifecycle: Vec<LnsLifecycleEvent>,
}

impl LnsLifecycleObserver for RefusalObserver {
    fn on_lifecycle_event(&mut self, event: &LnsLifecycleEvent) {
        self.lifecycle.push(event.clone());
    }
}

fn run_ordinary(
    problem: &mut MultiRepairProblem,
    evaluator: &mut RefusalEvaluator,
    candidates: Vec<CandidateSpec>,
    observer: &mut RefusalObserver,
) -> Result<LnsReport, Box<LnsRunError>> {
    run_lns_with_decision_and_objective_evidence(
        problem,
        &mut NamedSelector::new(vec!["pool"]),
        &BatchBackend::new(vec![("pool", candidates)]),
        LnsOptions::synthetic(73, 1).with_archive(LnsArchiveOptions::elite(4)),
        objective_context("run:ordinary-refusal"),
        evaluator,
        observer,
    )
    .map_err(Box::new)
}

#[test]
fn mixed_pool_refusal_rolls_back_once_without_reading_a_score_and_continues() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut evaluator = RefusalEvaluator {
        refuse_values: vec![8],
        ..RefusalEvaluator::default()
    };
    let mut observer = RefusalObserver::default();
    let report = run_ordinary(
        &mut problem,
        &mut evaluator,
        vec![
            CandidateSpec::new("refused", 8, 0),
            CandidateSpec::new("selected", 4, 1),
        ],
        &mut observer,
    )
    .expect("declared refusal must allow the valid sibling to commit");

    assert_eq!(problem.focus, 4);
    assert_eq!(problem.applied_values, [8, 4, 4]);
    assert_eq!(problem.undo_values, [8, 4]);
    assert!(!problem.score_observed_values().contains(&8));
    assert_eq!(evaluator.observed_values, [10, 8, 10, 4, 4]);
    assert!(
        !observer.lifecycle.iter().any(|event| matches!(event,
            LnsLifecycleEvent::TrialRolledBack(identity)
                if identity.candidate_id.as_ref().is_some_and(|id| id.as_str() == "refused")
        )),
        "unmeasured rollback must not fabricate a score-bearing lifecycle record"
    );

    let candidates = &report.iterations[0].candidate_evaluations;
    let refused = &candidates[0];
    assert_refused_candidate_has_no_measurement(refused);
    assert!(candidates[1].selected());
    assert_eq!(report.accepted_count, 1);
    assert_eq!(report.best_score.score.values(), [4, 0]);
    assert!(
        report
            .archive
            .entries
            .iter()
            .all(|entry| entry.score.score.values() != [8, 0])
    );

    let stream = report.decision_stream.as_ref().expect("decision stream");
    stream
        .validate()
        .expect("refused proposal joins its rollback and sibling");
    assert_ordinary_trial_rollback_bindings(&report);
    assert_refused_proposal_is_unselectable(stream, refused);

    let expected = serde_json::to_value(evidence_sink::Diagnostic::of((), &refusal_cause(8)))
        .expect("whole diagnostic");
    assert_eq!(
        serde_json::to_value(refused.refusal().expect("refusal")).expect("refusal JSON"),
        expected
    );
    let wire = serde_json::to_value(&report).expect("report JSON");
    let decoded = LnsReport::from_json(&serde_json::to_vec(&wire).expect("report bytes"))
        .expect("current report reader preserves refusal");
    assert_eq!(
        serde_json::to_value(decoded).expect("decoded report JSON"),
        wire
    );
}

fn assert_refused_candidate_has_no_measurement(
    refused: &constraint_solver_core::RepairCandidateEvaluation,
) {
    assert_eq!(
        refused.outcome(),
        RepairCandidateEvaluationOutcome::Refused,
        "the rejected trial remains an explicit unmeasured refusal"
    );
    assert!(
        refused.post_apply_score().is_none(),
        "a refusal has no measured score"
    );
    assert!(
        refused.post_fingerprint().is_none(),
        "a refusal has no measured fingerprint"
    );
    assert!(
        refused.score_delta().is_none(),
        "unmeasured trials cannot carry score movement"
    );
    assert!(
        refused.score_delta_error().is_none(),
        "no score arithmetic ran for the refusal"
    );
    assert!(
        refused.memory().is_none(),
        "memory cannot evaluate an unmeasured candidate"
    );
    assert!(
        refused.acceptance().is_none(),
        "acceptance cannot evaluate an unmeasured candidate"
    );
    assert!(
        refused.objective_evidence().is_none(),
        "a refusal retains no objective measurement authority"
    );
    assert!(
        !refused.selected(),
        "an unmeasured candidate cannot be selected"
    );
}

fn assert_refused_proposal_is_unselectable(
    stream: &constraint_solver_core::LnsDecisionStream,
    refused: &constraint_solver_core::RepairCandidateEvaluation,
) {
    let proposal = stream
        .proposal_decisions()
        .next()
        .expect("refused proposal");
    assert_eq!(
        proposal.disposition,
        LnsProposalDisposition::EvaluationRefused,
        "the public proposal retains the same refusal disposition"
    );
    assert!(
        proposal.candidate_score().is_none(),
        "refused proposals have no candidate score"
    );
    assert!(
        proposal.model_feasibility_status().is_none(),
        "a refusal cannot assert measured feasibility"
    );
    assert!(
        proposal.objective_bindings().is_empty(),
        "a refusal has no measured objective bindings"
    );
    assert!(
        proposal.owned_objective_deltas().is_empty(),
        "a refusal has no measured objective deltas"
    );
    assert_eq!(
        proposal.refusal(),
        refused.refusal(),
        "the proposal preserves the complete candidate refusal"
    );
    assert!(
        !proposal.accepted_set_member,
        "a refusal cannot enter the accepted set"
    );
    assert!(
        !proposal.selected,
        "a refusal cannot acquire selection authority"
    );
    assert_eq!(
        stream.applied_steps().count(),
        1,
        "only the measured sibling commits a step"
    );
    assert_eq!(
        stream
            .applied_steps()
            .next()
            .expect("selected step")
            .accepted_proposals
            .len(),
        1,
        "the committed step contains only the measured accepted sibling"
    );
}

fn assert_ordinary_trial_rollback_bindings(report: &LnsReport) {
    let stream = report.decision_stream.as_ref().expect("decision stream");
    let source = stream
        .events
        .iter()
        .find_map(|event| {
            if let LnsDecisionEvent::SearchRunStartedTransition(source) = event {
                Some(source)
            } else {
                None
            }
        })
        .expect("initial searchable state");
    let rollbacks = stream
        .events
        .iter()
        .filter_map(|event| {
            if let LnsDecisionEvent::TrialRollbackTransition(rollback) = event {
                Some(rollback)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let candidates = &report.iterations[0].candidate_evaluations;
    assert_eq!(
        rollbacks.len(),
        candidates.len(),
        "each trial has exactly one public rollback record"
    );
    assert_eq!(
        source.initial_score, report.seed_score,
        "ordinary trials begin at the reported seed"
    );
    for (rollback, candidate) in rollbacks.into_iter().zip(candidates) {
        let expected = constraint_solver_core::LnsProposalDecisionIdentity::from_origin(
            stream.run_id.clone(),
            &candidate.proposal_origin,
        );
        assert_eq!(
            rollback.proposal, expected,
            "rollback identity binds the exact candidate occurrence"
        );
        assert_eq!(
            rollback.source_visit, source.visit,
            "every trial restores the original source visit"
        );
        let proposal = stream
            .proposal_decisions()
            .find(|proposal| proposal.identity == expected)
            .expect("rollback binds the exact completed proposal");
        assert_eq!(
            proposal.source_visit, rollback.source_visit,
            "rollback and proposal share one source visit"
        );
        assert_eq!(
            proposal.current_score, source.initial_score,
            "proposal scoring uses the restored state"
        );
        assert_eq!(
            proposal.pre_fingerprint, candidate.pre_fingerprint,
            "proposal projection preserves the reported fingerprint"
        );
        assert!(
            rollback.record_ordinal < proposal.record_ordinal,
            "rollback must precede the completed proposal record"
        );
    }
}

#[test]
fn all_refused_pool_preserves_the_current_state_and_archive() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut evaluator = RefusalEvaluator {
        refuse_values: vec![8, 6],
        ..RefusalEvaluator::default()
    };
    let report = run_ordinary(
        &mut problem,
        &mut evaluator,
        vec![
            CandidateSpec::new("refused:a", 8, 0),
            CandidateSpec::new("refused:b", 6, 1),
        ],
        &mut RefusalObserver::default(),
    )
    .expect("all refused trials are a completed search step");
    let baseline = run_lns_with_decision_and_objective_evidence(
        &mut MultiRepairProblem::new(10).with_fingerprints(),
        &mut NamedSelector::new(Vec::new()),
        &BatchBackend::new(Vec::new()),
        LnsOptions::synthetic(73, 0).with_archive(LnsArchiveOptions::elite(4)),
        objective_context("run:unchanged-baseline"),
        &mut RefusalEvaluator::default(),
        &mut RefusalObserver::default(),
    )
    .expect("zero-iteration run-start state");

    assert_eq!(problem.focus, 10);
    assert_eq!(problem.undo_values, [8, 6]);
    assert_eq!(problem.applied_values, [8, 6]);
    assert_eq!(report.accepted_count, 0);
    assert_eq!(report.best_score, baseline.best_score);
    assert_eq!(report.returned_score, baseline.returned_score);
    assert_eq!(report.archive, baseline.archive);
    assert!(
        report.iterations[0]
            .candidate_evaluations
            .iter()
            .all(|candidate| matches!(candidate.evaluation, TrialMeasurement::Refused(_)))
    );
    let stream = report.decision_stream.as_ref().expect("stream");
    assert_eq!(stream.proposal_decisions().count(), 2);
    assert_eq!(stream.applied_steps().count(), 0);
    assert_eq!(stream.best_promotions().count(), 0);
    stream.validate().expect("all-refused canonical stream");
}

#[test]
fn actually_measured_hard_invalid_candidate_remains_a_measured_rejection() {
    let mut evaluator = RefusalEvaluator {
        hard_invalid_values: vec![8],
        ..RefusalEvaluator::default()
    };
    let report = run_ordinary(
        &mut MultiRepairProblem::new(10).with_fingerprints(),
        &mut evaluator,
        vec![CandidateSpec::new("hard-invalid", 8, 0)],
        &mut RefusalObserver::default(),
    )
    .expect("measured infeasibility is rejected by acceptance");
    let candidate = &report.iterations[0].candidate_evaluations[0];
    assert!(matches!(
        candidate.evaluation,
        TrialMeasurement::Evaluated(_)
    ));
    assert_eq!(
        candidate.post_apply_score().expect("real score").status,
        constraint_solver_core::EvaluationStatus::ModelInfeasible
    );
    assert_eq!(
        candidate.outcome(),
        RepairCandidateEvaluationOutcome::RejectedByAcceptance
    );
    assert!(candidate.refusal().is_none());
    assert_eq!(report.accepted_count, 0);
}

#[test]
fn refusal_reader_cannot_coexist_with_measured_payload_or_a_selected_claim() {
    let report = run_ordinary(
        &mut MultiRepairProblem::new(10).with_fingerprints(),
        &mut RefusalEvaluator {
            refuse_values: vec![8],
            ..RefusalEvaluator::default()
        },
        vec![CandidateSpec::new("refused", 8, 0)],
        &mut RefusalObserver::default(),
    )
    .expect("refused report");
    let candidate = &report.iterations[0].candidate_evaluations[0];
    let mut wire = serde_json::to_value(candidate).expect("candidate JSON");
    wire["evaluation"]["evaluated"] = serde_json::json!({"post_apply_score": report.seed_score});
    let error = serde_json::from_value::<constraint_solver_core::RepairCandidateEvaluation>(wire)
        .expect_err("a candidate cannot be refused and measured simultaneously");
    assert_eq!(error.classify(), serde_json::error::Category::Data);
    assert_eq!(
        error.to_string(),
        "invalid value: map, expected map with a single key"
    );

    let mut stream = report.decision_stream.expect("stream");
    let proposal = stream
        .events
        .iter_mut()
        .find_map(|event| {
            if let LnsDecisionEvent::ProposalDecision(proposal) = event {
                Some(proposal)
            } else {
                None
            }
        })
        .expect("proposal");
    proposal.selected = true;
    proposal.accepted_set_member = true;
    proposal.disposition = LnsProposalDisposition::SelectedApplied;
    let forged_identity = proposal.identity.clone();
    assert_eq!(
        stream.validate(),
        Err(constraint_solver_core::LnsDecisionStreamError::continuity(
            constraint_solver_core::VisitContinuityViolation::SelectedProposalNeverApplied {
                proposal: Box::new(forged_identity),
            }
        )),
        "a forged selection has no actual applied-state transition"
    );
}
