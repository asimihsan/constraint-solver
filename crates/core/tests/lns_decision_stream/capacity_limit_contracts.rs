// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Boundary and deep-exploration evidence-capacity contracts.

use super::*;

struct BoundSelector {
    proposal_bound: u64,
    select_calls: usize,
}

impl constraint_solver_core::NeighborhoodSelector<MultiRepairProblem> for BoundSelector {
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

impl constraint_solver_core::DecisionEvidenceBoundedSelector<MultiRepairProblem> for BoundSelector {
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

#[derive(Default)]
struct CountingEvaluator {
    calls: usize,
}

impl constraint_solver_core::ObjectiveStateEvaluator<MultiRepairProblem> for CountingEvaluator {
    fn evaluate(
        &mut self,
        _problem: &MultiRepairProblem,
        _contract: &constraint_solver_core::ValidatedObjectiveObservationContract,
    ) -> Result<
        constraint_solver_core::EvaluatedObjectiveState,
        constraint_solver_core::ObjectiveObservationCaptureError,
    > {
        self.calls += 1;
        Err(
            constraint_solver_core::ObjectiveObservationCaptureError::evaluation_failed(
                "preflight must not call evaluator",
            ),
        )
    }
}

#[test]
fn objective_frontdoor_rejects_disabled_context_without_calling_evaluator_or_capacity() {
    let (mut problem, _selector, backend, options) = fixture();
    let mut selector = BoundSelector {
        proposal_bound: u64::MAX,
        select_calls: 0,
    };
    let mut evaluator = CountingEvaluator::default();
    let mut observer = RecordingObserver::default();

    let error = constraint_solver_core::run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        LnsDecisionEvidenceContext::new("run:disabled", "config:disabled").expect("context"),
        &mut evaluator,
        &mut observer,
    )
    .expect_err("objective frontdoor requires enabled contract");

    assert_eq!(
        error,
        constraint_solver_core::LnsRunError::ObjectiveContractRequired
    );
    assert_eq!(evaluator.calls, 0);
    assert_eq!(problem.domain_observation_calls(), 0);
    assert_eq!(problem.applied_values, Vec::<i64>::new());
    assert_eq!(selector.select_calls, 0);
    assert_eq!(observer.events(), []);
}

#[test]
fn capacity_overflow_fails_before_problem_selector_or_observer_side_effects() {
    for proposal_bound in [u64::MAX - 1, u64::MAX] {
        let (mut problem, _selector, backend, options) = fixture();
        let mut selector = BoundSelector {
            proposal_bound,
            select_calls: 0,
        };
        let mut observer = RecordingObserver::default();
        let error = run_lns_with_decision_evidence(
            &mut problem,
            &mut selector,
            &backend,
            options,
            LnsDecisionEvidenceContext::new("run:overflow", "config:overflow")
                .expect("valid context"),
            &mut observer,
        )
        .expect_err("whole-run evidence capacity must reject overflow");

        assert!(matches!(
            error,
            constraint_solver_core::LnsRunError::DecisionEvidenceCapacity(
                constraint_solver_core::LnsDecisionEvidenceCapacityError::ArithmeticOverflow { .. }
            )
        ));
        assert_eq!(problem.applied_values, Vec::<i64>::new());
        assert_eq!(problem.domain_observation_calls(), 0);
        assert_eq!(selector.select_calls, 0);
        assert_eq!(observer.events(), []);
    }
}

#[test]
fn exact_empty_run_capacity_is_admitted_and_filled_without_runtime_exhaustion() {
    let (mut problem, _selector, backend, _options) = fixture();
    let mut selector = BoundSelector {
        proposal_bound: 0,
        select_calls: 0,
    };
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(1, 0),
        LnsDecisionEvidenceContext::new("run:exact-empty", "config:exact-empty").expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("exact admitted capacity");
    let stream = report.decision_stream.expect("stream");

    assert_eq!(stream.events.len(), 2);
    assert_eq!(selector.select_calls, 0);
    let constraint_solver_core::LnsDecisionEvent::SearchRunStartedTransition(start) =
        &stream.events[0]
    else {
        panic!("run start");
    };
    let constraint_solver_core::LnsDecisionEvent::TerminalReturnedStateTransition(terminal) =
        &stream.events[1]
    else {
        panic!("terminal");
    };
    assert_eq!(terminal.last_searchable_visit, start.visit);
    assert_eq!(
        terminal.source,
        constraint_solver_core::TerminalReturnedStateSource::RunStart
    );
    assert_eq!(terminal.returned_score, start.initial_score);
    assert_eq!(terminal.returned_fingerprint, start.initial_fingerprint);
}

#[test]
fn deep_width_one_exploration_stays_inside_its_admitted_record_capacity() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["root", "next", "last"]);
    let backend = BatchBackend::new(vec![
        ("root", vec![CandidateSpec::new("candidate:root", 8, 2)]),
        ("next", vec![CandidateSpec::new("candidate:next", 6, 4)]),
        ("last", vec![CandidateSpec::new("candidate:last", 4, 6)]),
    ]);
    let options = LnsOptions::synthetic(17, 1).with_exploration(
        LnsExplorationConfig::disabled()
            .with_startup_iterations(1)
            .with_operator_repeat_attempts(1)
            .with_max_sequence_depth(3),
    );
    let admitted = constraint_solver_core::LnsDecisionEvidenceCapacity::for_run::<
        MultiRepairProblem,
        _,
    >(&selector, &options)
    .expect("capacity");
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        LnsDecisionEvidenceContext::new("run:deep-capacity", "config:deep-capacity")
            .expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("admitted deep exploration");
    let stream = report.decision_stream.expect("stream");

    assert!(u64::try_from(stream.events.len()).expect("record count") <= admitted.max_records);
    assert!(
        stream
            .step_decisions()
            .filter(|step| {
                step.outcome
                    == constraint_solver_core::LnsStepDecisionOutcome::OperatorVisitsEvaluated
            })
            .count()
            >= 2,
        "root and continuation sweeps both consume synthetic selection records"
    );
}
