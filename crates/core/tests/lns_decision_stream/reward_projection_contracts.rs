// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact selected-proposal reward projection contracts.

use super::*;
use crate::capacity_contracts::{ScriptedEvaluator, objective_context};
use constraint_solver_core::{
    LnsExplorationConfig, NeighborhoodOutcomeKind, OPERATOR_REWARD_EVENT_SCHEMA_VERSION,
    OperatorRewardEvent, OperatorRewardEventValidationError, OperatorRewardLedger,
    OperatorRewardObservation, OperatorRewardProjectionError, RepairCandidateId, RunMetadata,
    RunTier, lns::run_lns_with_decision_and_objective_evidence,
};

fn objective_report() -> constraint_solver_core::LnsReport {
    let (mut problem, mut selector, backend, options) = fixture();
    let mut evaluator = ScriptedEvaluator::valid();
    run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        objective_context("run:reward-projection"),
        &mut evaluator,
        &mut RecordingObserver::default(),
    )
    .expect("objective run")
}

fn observation() -> OperatorRewardObservation {
    OperatorRewardObservation::new(RunMetadata::new(
        "lns-reward",
        "projection",
        "hash:reward-projection",
        17,
        RunTier::Dev,
    ))
}

#[test]
fn multi_proposal_reward_joins_only_selected_applied_occurrence() {
    let report = objective_report();
    let iteration = report.iterations.first().expect("iteration").clone();
    let stream = report.decision_stream.expect("stream");
    assert_eq!(stream.proposal_decisions().count(), 2);

    let mut legacy_ledger = OperatorRewardLedger::new();
    let legacy = legacy_ledger.record_iteration(
        observation(),
        &iteration,
        NeighborhoodOutcomeKind::NewBest,
        1,
    );
    let mut projected_ledger = OperatorRewardLedger::new();
    let projected = projected_ledger
        .record_iteration_with_decision_stream(
            observation(),
            &iteration,
            NeighborhoodOutcomeKind::NewBest,
            1,
            &stream,
        )
        .expect("exact projection");

    let event = projected.first().expect("reward event");
    assert_eq!(event.reward_class, legacy[0].reward_class);
    assert_eq!(event.reward_points, legacy[0].reward_points);
    assert_eq!(event.objective_delta, legacy[0].objective_delta);
    assert_eq!(
        event
            .selected_proposal
            .as_ref()
            .map(|identity| identity.candidate_id.as_str()),
        Some("candidate:selected")
    );
    assert_eq!(event.owned_objective_deltas, Some(Vec::new()));
    event.validate().expect("valid projected reward");
    assert_eq!(projected_ledger.retained_events(), projected);
}

#[test]
fn reward_projection_rejects_selected_candidate_without_exact_applied_occurrence() {
    let report = objective_report();
    let mut iteration = report.iterations.first().expect("iteration").clone();
    let stream = report.decision_stream.expect("stream");
    iteration.selected_candidate_id = Some(RepairCandidateId::from("candidate:other"));

    let error = OperatorRewardLedger::new()
        .record_iteration_with_decision_stream(
            observation(),
            &iteration,
            NeighborhoodOutcomeKind::NewBest,
            1,
            &stream,
        )
        .expect_err("fabricated selected candidate must fail");
    assert_eq!(
        error,
        OperatorRewardProjectionError::InvalidReportSelectedProposal
    );
}

#[test]
fn exploration_reward_joins_selected_proposal_in_installed_trajectory() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["root"]);
    let backend = BatchBackend::new(vec![(
        "root",
        vec![CandidateSpec::new("candidate:root", 8, 2)],
    )]);
    let options = LnsOptions::synthetic(17, 1).with_exploration(
        LnsExplorationConfig::disabled()
            .with_startup_iterations(1)
            .with_operator_repeat_attempts(1),
    );
    let mut evaluator = ScriptedEvaluator::valid();
    let report = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        objective_context("run:reward-exploration"),
        &mut evaluator,
        &mut RecordingObserver::default(),
    )
    .expect("exploration run");
    let iteration = report.iterations.first().expect("committed iteration");
    let stream = report.decision_stream.as_ref().expect("stream");

    let events = OperatorRewardLedger::new()
        .record_iteration_with_decision_stream(
            observation(),
            iteration,
            NeighborhoodOutcomeKind::NewBest,
            1,
            stream,
        )
        .expect("installed speculative proposal joins exactly");
    assert_eq!(
        events[0]
            .selected_proposal
            .as_ref()
            .map(|identity| identity.candidate_id.as_str()),
        Some("candidate:root")
    );
}

#[test]
fn stale_reward_event_decodes_but_fails_closed_validation() {
    let report = objective_report();
    let iteration = report.iterations.first().expect("iteration").clone();
    let stream = report.decision_stream.expect("stream");
    let event = OperatorRewardLedger::new()
        .record_iteration_with_decision_stream(
            observation(),
            &iteration,
            NeighborhoodOutcomeKind::NewBest,
            1,
            &stream,
        )
        .expect("projection")
        .remove(0);
    let mut value = serde_json::to_value(event).expect("serialize reward");
    value["schema_version"] = serde_json::json!(1_u32);
    let stale: OperatorRewardEvent = serde_json::from_value(value).expect("decode stale envelope");
    assert_eq!(
        stale.validate(),
        Err(OperatorRewardEventValidationError::UnsupportedVersion {
            expected: OPERATOR_REWARD_EVENT_SCHEMA_VERSION,
            actual: 1,
        })
    );
}
