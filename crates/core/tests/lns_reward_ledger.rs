// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! ALNS operator reward-ledger tests.

#![expect(
    clippy::expect_used,
    clippy::missing_assert_message,
    reason = "test fixtures should fail loudly and use dense structural assertions"
)]

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use std::num::NonZeroUsize;

use constraint_solver_core::{
    CheckerStatus, ControllerObservationId, EvaluationStatus, LnsBuiltRepairStatus,
    LnsRepairStatus, MeasuredRepairCandidateOutcome, MultiLevelScore, NeighborhoodOutcomeKind,
    NeighborhoodSampleId, OPERATOR_REWARD_EVENT_SCHEMA_VERSION, OperatorRewardConfig,
    OperatorRewardEvent, OperatorRewardLedger, OperatorRewardObservation, RepairCandidateId,
    RewardAccountingScope, RewardClass, RewardEffort, RewardEventRetention, RewardObjectiveDelta,
    RewardPoints, RewardReaction, ScoreArithmeticError, ScoreSchema,
};

#[path = "support/lns_reward_ledger.rs"]
pub mod lns_reward_ledger_support;

use lns_reward_ledger_support::{
    candidate_evaluation, feedback_with_sampling_decision, iteration_report_with_backend_estimate,
    run_metadata,
};

#[test]
fn reward_ledger_records_selected_and_sampled_not_repaired_events() {
    let feedback = feedback_with_sampling_decision(normalized_score(2, 10), normalized_score(1, 5));
    let observation = OperatorRewardObservation {
        run: run_metadata(),
        checker_status: CheckerStatus::Valid,
        effort: RewardEffort::from_candidate_count(2)
            .with_assignment_count(5)
            .with_deterministic_time_ms(10),
        controller_observation_id: Some(ControllerObservationId::from("controller:obs-1")),
    };
    let mut ledger = OperatorRewardLedger::new();

    let events = ledger.record_feedback(observation, &feedback);

    assert_eq!(events.len(), 2);
    assert_eq!(ledger.retained_events().len(), 2);
    assert!(matches!(
        ledger.config().event_retention,
        RewardEventRetention::Bounded { .. }
    ));
    let selected = events
        .iter()
        .find(|event| event.accounting_scope == RewardAccountingScope::RepairedAndEvaluated)
        .expect("selected repaired event should exist");
    assert_selected_repaired_event(selected);

    let rejected_sample = events
        .iter()
        .find(|event| event.accounting_scope == RewardAccountingScope::SampledNotRepaired)
        .expect("sampled-not-repaired event should exist");
    assert_sampled_not_repaired_event(rejected_sample);

    assert_reward_summary(&ledger);
}

#[test]
fn reward_event_rejects_the_previous_envelope_version() {
    let feedback = feedback_with_sampling_decision(normalized_score(2, 10), normalized_score(1, 5));
    let events = OperatorRewardLedger::new().record_feedback(
        OperatorRewardObservation {
            run: run_metadata(),
            checker_status: CheckerStatus::Valid,
            effort: RewardEffort::from_candidate_count(1),
            controller_observation_id: None,
        },
        &feedback,
    );
    let mut stale = events
        .into_iter()
        .find(|event| event.accounting_scope == RewardAccountingScope::RepairedAndEvaluated)
        .expect("repair event should exist");
    stale.validate().expect("current event should validate");
    stale.schema_version -= 1;
    assert!(matches!(
        stale.validate(),
        Err(constraint_solver_core::OperatorRewardEventValidationError::UnsupportedVersion { .. })
    ));
}

#[test]
fn current_reward_event_rejects_retired_scalar_budget_shape() {
    let feedback = feedback_with_sampling_decision(normalized_score(2, 10), normalized_score(1, 5));
    let event = OperatorRewardLedger::new()
        .record_feedback(
            OperatorRewardObservation {
                run: run_metadata(),
                checker_status: CheckerStatus::Valid,
                effort: RewardEffort::from_candidate_count(1),
                controller_observation_id: None,
            },
            &feedback,
        )
        .into_iter()
        .find(|event| event.accounting_scope == RewardAccountingScope::RepairedAndEvaluated)
        .expect("repair event should exist");
    let mut value = serde_json::to_value(event).expect("reward event JSON");
    value["credit"]["repair_budget"] = serde_json::json!({"SearchCycleLimit": 7_u64});
    serde_json::from_value::<OperatorRewardEvent>(value)
        .expect_err("current reward event must reject retired scalar budget");
}

fn assert_selected_repaired_event(selected: &OperatorRewardEvent) {
    assert_eq!(
        selected.schema_version,
        OPERATOR_REWARD_EVENT_SCHEMA_VERSION
    );
    assert_eq!(selected.reward_class, RewardClass::NewGlobalBest);
    assert!(matches!(
        selected.repair_status,
        Some(LnsRepairStatus::Built {
            outcome: LnsBuiltRepairStatus::Repaired,
            ..
        })
    ));
    assert_eq!(selected.checker_status, CheckerStatus::Valid);
    assert!(selected.accepted);
    assert_eq!(selected.candidate_count, 2);
    assert_eq!(
        selected
            .join_keys
            .neighborhood_sample_id
            .as_ref()
            .map(NeighborhoodSampleId::as_str),
        Some("sample:placement")
    );
    assert_eq!(
        selected
            .join_keys
            .repair_candidate_id
            .as_ref()
            .map(RepairCandidateId::as_str),
        Some("candidate:selected")
    );
    let objective_delta = selected
        .objective_delta
        .as_ref()
        .expect("selected event should carry objective delta");
    assert_eq!(objective_delta.values, vec![-1, -5]);
    assert_eq!(selected.reward_points, RewardPoints::new(100, 25));
    assert_eq!(
        selected
            .reward_rate
            .expect("selected event should have effort rate")
            .effort_units,
        17
    );
    assert_eq!(
        selected.event_id.as_str(),
        "reward|18:hash:reward-ledger|1:7|1:3|1:0|22:repaired-and-evaluated|16:sample:placement|18:candidate:selected|16:controller:obs-1"
    );
}

fn assert_sampled_not_repaired_event(event: &OperatorRewardEvent) {
    assert_eq!(event.reward_class, RewardClass::SampledNotRepaired);
    assert_eq!(event.reward_points, RewardPoints::new(0, 0));
    assert_eq!(event.repair_status, None);
    assert_eq!(event.checker_status, CheckerStatus::NotRun);
    assert_eq!(event.candidate_count, 0);
    assert_eq!(
        event
            .join_keys
            .neighborhood_sample_id
            .as_ref()
            .map(NeighborhoodSampleId::as_str),
        Some("sample:route")
    );
    assert_eq!(event.join_keys.repair_candidate_id, None);
}

fn assert_reward_summary(ledger: &OperatorRewardLedger) {
    let selector_summaries = ledger
        .summaries_for_selector("sampling-selector")
        .collect::<Vec<_>>();
    assert_eq!(selector_summaries.len(), 2);
    let selected_summary = selector_summaries
        .iter()
        .find(|summary| {
            summary
                .credit
                .destroy_family
                .as_ref()
                .is_some_and(|id| id.as_str() == "placement-then-reroute")
        })
        .expect("selected family summary should exist");
    assert_eq!(selected_summary.repaired_event_count, 1);
    assert_eq!(selected_summary.current_segment.event_count, 1);
    assert_eq!(selected_summary.current_segment.quality_reward_sum, 100);
}

#[test]
fn reward_ledger_serializes_with_json_friendly_summary_rows() {
    let feedback = feedback_with_sampling_decision(normalized_score(2, 10), normalized_score(1, 5));
    let config = OperatorRewardConfig::builder()
        .event_retention(RewardEventRetention::SummaryOnly)
        .build();
    let mut ledger = OperatorRewardLedger::with_config(config);

    let events = ledger.record_feedback(OperatorRewardObservation::new(run_metadata()), &feedback);
    let encoded = serde_json::to_string(&ledger).expect("reward ledger should serialize to JSON");
    let decoded: OperatorRewardLedger =
        serde_json::from_str(&encoded).expect("reward ledger should deserialize from JSON");

    assert_eq!(events.len(), 2);
    assert_eq!(ledger.retained_events(), []);
    assert_eq!(decoded.summaries().count(), 2);
    assert_eq!(decoded.retained_events(), []);
}

#[test]
fn bounded_retention_keeps_latest_event_rows() {
    let config = OperatorRewardConfig::builder()
        .event_retention(RewardEventRetention::Bounded {
            max_events: NonZeroUsize::new(2).expect("retention limit should be non-zero"),
        })
        .build();
    let mut ledger = OperatorRewardLedger::with_config(config);

    for iteration in 0..3 {
        let mut feedback =
            feedback_with_sampling_decision(normalized_score(2, 10), normalized_score(1, 5));
        feedback.iteration = iteration;
        ledger.record_feedback(OperatorRewardObservation::new(run_metadata()), &feedback);
    }

    let retained_iterations = ledger
        .retained_events()
        .iter()
        .map(|event| event.iteration)
        .collect::<Vec<_>>();
    let summary_event_count = ledger
        .summaries()
        .map(|summary| summary.event_count)
        .sum::<u64>();

    assert_eq!(retained_iterations, vec![2, 2]);
    assert_eq!(summary_event_count, 6);
}

#[test]
fn reward_feedback_can_preserve_rejected_representative_candidate_join() {
    let mut feedback =
        feedback_with_sampling_decision(normalized_score(2, 10), normalized_score(3, 10));
    feedback.outcome = NeighborhoodOutcomeKind::Rejected;
    feedback.selected_candidate_id = None;
    feedback.representative_candidate_id = None;
    let mut ledger = OperatorRewardLedger::new();

    let events = ledger.record_feedback_with_representative_candidate(
        OperatorRewardObservation::new(run_metadata()),
        &feedback,
        Some(RepairCandidateId::from("candidate:rejected-representative")),
    );

    let rejected = events
        .iter()
        .find(|event| event.accounting_scope == RewardAccountingScope::RepairedAndEvaluated)
        .expect("repaired rejected event should exist");
    assert_eq!(rejected.reward_class, RewardClass::Rejected);
    assert_eq!(
        rejected
            .join_keys
            .repair_candidate_id
            .as_ref()
            .map(RepairCandidateId::as_str),
        Some("candidate:rejected-representative")
    );
}

#[test]
fn iteration_report_records_rejected_representative_candidate_join() {
    let mut report = iteration_report_with_backend_estimate(normalized_score(9, 9));
    report.accepted = false;
    report.selected_candidate_id = None;
    report.representative_candidate_id =
        Some(RepairCandidateId::from("candidate:rejected-representative"));
    report.candidate_evaluations = vec![
        candidate_evaluation(
            "candidate:first",
            0,
            MeasuredRepairCandidateOutcome::RejectedByAcceptance,
        ),
        candidate_evaluation(
            "candidate:rejected-representative",
            1,
            MeasuredRepairCandidateOutcome::RejectedByAcceptance,
        ),
    ];
    let mut ledger = OperatorRewardLedger::new();

    let events = ledger.record_iteration(
        OperatorRewardObservation::new(run_metadata()),
        &report,
        NeighborhoodOutcomeKind::Rejected,
        10,
    );

    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0]
            .join_keys
            .repair_candidate_id
            .as_ref()
            .map(RepairCandidateId::as_str),
        Some("candidate:rejected-representative")
    );
    assert!(
        events[0]
            .event_id
            .as_str()
            .contains("33:candidate:rejected-representative")
    );
}

#[test]
fn reward_rates_and_objective_deltas_are_overflow_safe() {
    let before = normalized_score(i64::MAX, i64::MAX);
    let after = normalized_score(i64::MIN, i64::MIN);

    let error = RewardObjectiveDelta::between(&before, &after)
        .expect_err("unrepresentable i64 delta should be rejected");
    assert!(matches!(error, ScoreArithmeticError::DeltaOverflow { .. }));

    let rate = RewardPoints::new(7, 3)
        .rate_per_effort(
            &RewardEffort::from_candidate_count(2)
                .with_assignment_count(7)
                .with_failure_count(1),
        )
        .expect("positive effort should produce a rate");
    assert_eq!(rate.effort_units, 10);
    assert_eq!(rate.points_per_thousand_effort, 1_000);
}

#[test]
fn reward_objective_delta_rejects_schema_mismatch() {
    let before = normalized_score(0, 1);
    let after = MultiLevelScore::from_values(
        ScoreSchema::new("reward:other", 1, ["required", "quality"])
            .expect("valid reward test schema"),
        [0, 0],
    )
    .expect("score matches schema")
    .evaluated(EvaluationStatus::ModelFeasible);

    assert_eq!(
        RewardObjectiveDelta::between(&before, &after),
        Err(ScoreArithmeticError::SchemaMismatch)
    );
}

#[test]
fn backend_score_estimates_are_not_reward_authority() {
    let optimistic = iteration_report_with_backend_estimate(normalized_score(-9_999, -9_999));
    let mut pessimistic = optimistic.clone();
    pessimistic.repair_score_estimate = Some(normalized_score(9_999, 9_999).score);
    let observation = OperatorRewardObservation {
        run: run_metadata(),
        checker_status: CheckerStatus::Valid,
        effort: RewardEffort::from_candidate_count(1),
        controller_observation_id: None,
    };
    let mut optimistic_ledger = OperatorRewardLedger::new();
    let mut pessimistic_ledger = OperatorRewardLedger::new();

    let optimistic_events = optimistic_ledger.record_iteration(
        observation.clone(),
        &optimistic,
        NeighborhoodOutcomeKind::AcceptedImprovement,
        10,
    );
    let pessimistic_events = pessimistic_ledger.record_iteration(
        observation,
        &pessimistic,
        NeighborhoodOutcomeKind::AcceptedImprovement,
        10,
    );

    assert_eq!(optimistic_events.len(), 1);
    assert_eq!(pessimistic_events.len(), 1);
    assert_eq!(
        optimistic_events[0].reward_points,
        pessimistic_events[0].reward_points
    );
    assert_eq!(
        optimistic_events[0].objective_delta,
        pessimistic_events[0].objective_delta
    );
    assert_eq!(
        optimistic_events[0]
            .join_keys
            .repair_candidate_id
            .as_ref()
            .map(RepairCandidateId::as_str),
        Some("candidate:representative")
    );
    assert_eq!(
        optimistic_events[0].reward_class,
        RewardClass::AcceptedImprovement
    );
}

#[test]
fn reward_config_builder_supports_defaulted_public_config() {
    let config = OperatorRewardConfig::builder()
        .reaction(RewardReaction::new(500))
        .build();
    let ledger = OperatorRewardLedger::with_config(config);

    assert_eq!(ledger.config().reaction, RewardReaction::new(500));
    assert_eq!(
        ledger.config().reward_table.new_best,
        RewardPoints::new(100, 20)
    );
}
