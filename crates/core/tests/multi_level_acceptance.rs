// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Multi-level acceptance policy contract tests.

#![allow(
    clippy::assertions_on_result_states,
    clippy::expect_used,
    reason = "Contract fixtures and explicit rejection probes use Result state assertions."
)]

use std::collections::BTreeMap;

use constraint_solver_core::{
    AcceptanceObservationError, AcceptanceOutcome, AcceptancePolicyName,
    AcceptancePolicyParameters, AcceptanceReason, AcceptanceScoreRole, EvaluationStatus,
    MULTI_LEVEL_ACCEPTANCE_REPORT_SCHEMA_VERSION, MultiLevelAcceptanceFailure,
    MultiLevelAcceptancePolicyConfig, MultiLevelAcceptanceThresholds, MultiLevelScore,
    ScoreLevelId, ScoreSchema, ThresholdConfigError,
};

fn schema() -> ScoreSchema {
    ScoreSchema::new("layout", 1, ["hard", "quality", "aesthetic"]).expect("schema")
}

fn evaluated(values: [i64; 3], status: EvaluationStatus) -> constraint_solver_core::EvaluatedScore {
    MultiLevelScore::from_values(schema(), values)
        .expect("score")
        .evaluated(status)
}

fn feasible(values: [i64; 3]) -> constraint_solver_core::EvaluatedScore {
    evaluated(values, EvaluationStatus::ModelFeasible)
}

#[test]
fn greedy_not_worse_and_late_use_all_three_lexicographic_levels() {
    let initial = feasible([0, 5, 9]);
    let greedy = MultiLevelAcceptancePolicyConfig::greedy()
        .state(&initial)
        .expect("state");
    let better_last = feasible([0, 5, 8]);
    assert_eq!(
        greedy.decide(&initial, &better_last, &better_last).outcome,
        AcceptanceOutcome::AcceptedImprovement
    );

    let not_worse = MultiLevelAcceptancePolicyConfig::not_worse()
        .state(&initial)
        .expect("state");
    assert_eq!(
        not_worse.decide(&initial, &initial, &initial).outcome,
        AcceptanceOutcome::AcceptedNonImprovement
    );

    let mut late = MultiLevelAcceptancePolicyConfig::late(2)
        .state(&initial)
        .expect("state");
    let improved = late.decide(&initial, &better_last, &better_last);
    assert_eq!(
        improved.schema_version,
        MULTI_LEVEL_ACCEPTANCE_REPORT_SCHEMA_VERSION
    );
    assert_eq!(
        serde_json::to_value(&improved).expect("serialize acceptance report")["schema_version"],
        serde_json::json!(MULTI_LEVEL_ACCEPTANCE_REPORT_SCHEMA_VERSION)
    );
    late.observe(&improved).expect("accepted observation");
    let threshold_only = feasible([0, 5, 9]);
    assert_eq!(
        late.decide(&better_last, &threshold_only, &better_last)
            .outcome,
        AcceptanceOutcome::AcceptedNonImprovement
    );
}

#[test]
fn threshold_config_requires_exact_non_negative_schema_map() {
    let schema = schema();
    let complete = BTreeMap::from([
        (ScoreLevelId::from("hard"), 0),
        (ScoreLevelId::from("quality"), 2),
        (ScoreLevelId::from("aesthetic"), 4),
    ]);
    MultiLevelAcceptanceThresholds::new(&schema, complete).expect("complete thresholds");

    let missing = BTreeMap::from([
        (ScoreLevelId::from("hard"), 0),
        (ScoreLevelId::from("quality"), 2),
    ]);
    assert!(matches!(
        MultiLevelAcceptanceThresholds::new(&schema, missing),
        Err(ThresholdConfigError::MissingLevel { .. })
    ));
    let extra = BTreeMap::from([
        (ScoreLevelId::from("hard"), 0),
        (ScoreLevelId::from("quality"), 2),
        (ScoreLevelId::from("aesthetic"), 4),
        (ScoreLevelId::from("unknown"), 1),
    ]);
    assert!(matches!(
        MultiLevelAcceptanceThresholds::new(&schema, extra),
        Err(ThresholdConfigError::ExtraLevel { .. })
    ));
    let negative = BTreeMap::from([
        (ScoreLevelId::from("hard"), 0),
        (ScoreLevelId::from("quality"), -1),
        (ScoreLevelId::from("aesthetic"), 4),
    ]);
    assert!(matches!(
        MultiLevelAcceptanceThresholds::new(&schema, negative),
        Err(ThresholdConfigError::NegativeLimit { .. })
    ));
}

#[test]
fn threshold_serde_revalidates_the_named_map() {
    let base = serde_json::json!({
        "schema": {"identity": {
            "name": "layout", "version": 1_u32,
            "levels": ["hard", "quality", "aesthetic"]
        }},
        "limits": {"hard": 0_i64, "quality": 2_i64, "aesthetic": 4_i64}
    });
    assert!(serde_json::from_value::<MultiLevelAcceptanceThresholds>(base.clone()).is_ok());
    let mut missing = base.clone();
    missing["limits"]
        .as_object_mut()
        .expect("map")
        .remove("quality");
    assert!(serde_json::from_value::<MultiLevelAcceptanceThresholds>(missing).is_err());
    let mut extra = base.clone();
    extra["limits"]["unknown"] = serde_json::json!(1_i64);
    assert!(serde_json::from_value::<MultiLevelAcceptanceThresholds>(extra).is_err());
    let mut negative = base;
    negative["limits"]["quality"] = serde_json::json!(-1_i64);
    assert!(serde_json::from_value::<MultiLevelAcceptanceThresholds>(negative).is_err());
}

#[test]
fn threshold_schema_mismatch_rejects_even_an_improving_candidate() {
    let current = feasible([0, 5, 9]);
    let candidate = feasible([0, 4, 9]);
    let other_schema =
        ScoreSchema::new("other", 1, ["hard", "quality", "aesthetic"]).expect("schema");
    let thresholds = MultiLevelAcceptanceThresholds::new(
        &other_schema,
        BTreeMap::from([
            (ScoreLevelId::from("hard"), 0),
            (ScoreLevelId::from("quality"), 0),
            (ScoreLevelId::from("aesthetic"), 0),
        ]),
    )
    .expect("thresholds");
    let policy = MultiLevelAcceptancePolicyConfig::greedy()
        .state(&current)
        .expect("state");
    let report = policy.decide_with_thresholds(&current, &candidate, &current, Some(&thresholds));
    assert_eq!(report.outcome, AcceptanceOutcome::Rejected);
    assert!(matches!(
        report.failure,
        Some(MultiLevelAcceptanceFailure::ThresholdSchemaMismatch { .. })
    ));
}

#[test]
fn thresholds_use_checked_per_level_deterioration_and_name_current_reference() {
    let current = feasible([0, i64::MIN, 0]);
    let candidate = feasible([0, i64::MAX, 0]);
    let best = current.clone();
    let thresholds = MultiLevelAcceptanceThresholds::new(
        &schema(),
        BTreeMap::from([
            (ScoreLevelId::from("hard"), 0),
            (ScoreLevelId::from("quality"), i64::MAX),
            (ScoreLevelId::from("aesthetic"), 0),
        ]),
    )
    .expect("thresholds");
    let policy = MultiLevelAcceptancePolicyConfig::greedy()
        .state(&current)
        .expect("state");
    let report = policy.decide_with_thresholds(&current, &candidate, &best, Some(&thresholds));
    assert_eq!(report.outcome, AcceptanceOutcome::Rejected);
    assert!(matches!(
        report.failure,
        Some(MultiLevelAcceptanceFailure::Arithmetic {
            reference: AcceptanceScoreRole::Current,
            ..
        })
    ));
}

#[test]
fn improving_extreme_delta_normalizes_to_zero_without_false_overflow() {
    let current = feasible([0, i64::MAX, 0]);
    let candidate = feasible([1, i64::MIN, 0]);
    let thresholds = MultiLevelAcceptanceThresholds::new(
        &schema(),
        BTreeMap::from([
            (ScoreLevelId::from("hard"), 1),
            (ScoreLevelId::from("quality"), 0),
            (ScoreLevelId::from("aesthetic"), 0),
        ]),
    )
    .expect("thresholds");
    let policy = MultiLevelAcceptancePolicyConfig::greedy()
        .state(&current)
        .expect("state");
    let report = policy.decide_with_thresholds(&current, &candidate, &current, Some(&thresholds));
    assert_eq!(report.outcome, AcceptanceOutcome::AcceptedNonImprovement);
    assert_eq!(report.failure, None);
    assert_eq!(report.deterioration.as_deref(), Some(&[1, 0, 0][..]));
}

#[test]
fn infeasible_candidate_is_rejected_before_policy_comparison() {
    let current = feasible([0, 5, 9]);
    let candidate = evaluated([0, 0, 0], EvaluationStatus::ModelInfeasible);
    let policy = MultiLevelAcceptancePolicyConfig::greedy()
        .state(&current)
        .expect("state");
    let report = policy.decide(&current, &candidate, &current);
    assert_eq!(report.outcome, AcceptanceOutcome::Rejected);
    assert!(matches!(
        report.failure,
        Some(MultiLevelAcceptanceFailure::InvalidStatus {
            role: AcceptanceScoreRole::Candidate,
            ..
        })
    ));
}

#[test]
fn invalid_current_and_mismatched_schema_reject_with_typed_roles() {
    let initial = feasible([0, 5, 9]);
    let policy = MultiLevelAcceptancePolicyConfig::greedy()
        .state(&initial)
        .expect("state");
    let invalid_current = evaluated([0, 5, 9], EvaluationStatus::ModelInfeasible);
    let report = policy.decide(&invalid_current, &initial, &initial);
    assert!(matches!(
        report.failure,
        Some(MultiLevelAcceptanceFailure::InvalidStatus {
            role: AcceptanceScoreRole::Current,
            ..
        })
    ));

    let other_schema =
        ScoreSchema::new("other", 1, ["hard", "quality", "aesthetic"]).expect("other schema");
    let candidate = MultiLevelScore::from_values(other_schema, [0, 4, 9])
        .expect("candidate")
        .evaluated(EvaluationStatus::ModelFeasible);
    let mismatch_report = policy.decide(&initial, &candidate, &initial);
    assert!(matches!(
        mismatch_report.failure,
        Some(MultiLevelAcceptanceFailure::SchemaMismatch {
            role: AcceptanceScoreRole::Candidate,
            ..
        })
    ));
}

#[test]
fn threshold_acceptance_records_checked_deterioration() {
    let current = feasible([0, 5, 9]);
    let candidate = feasible([0, 7, 4]);
    let thresholds = MultiLevelAcceptanceThresholds::new(
        &schema(),
        BTreeMap::from([
            (ScoreLevelId::from("hard"), 0),
            (ScoreLevelId::from("quality"), 2),
            (ScoreLevelId::from("aesthetic"), 0),
        ]),
    )
    .expect("thresholds");
    let policy = MultiLevelAcceptancePolicyConfig::greedy()
        .state(&current)
        .expect("state");
    let report = policy.decide_with_thresholds(&current, &candidate, &current, Some(&thresholds));
    assert_eq!(report.outcome, AcceptanceOutcome::AcceptedNonImprovement);
    assert_eq!(report.reason, AcceptanceReason::WithinPerLevelThresholds);
    assert_eq!(report.deterioration.as_deref(), Some(&[0, 2, 0][..]));
}

#[test]
fn late_observe_rejects_forged_reports_without_advancing_history() {
    let initial = feasible([0, 5, 9]);
    let candidate = feasible([0, 4, 9]);
    let mut state = MultiLevelAcceptancePolicyConfig::late(2)
        .state(&initial)
        .expect("state");
    let valid = state.decide(&initial, &candidate, &initial);

    let mut wrong_policy = valid.clone();
    wrong_policy.policy = AcceptancePolicyName::Greedy;
    assert!(matches!(
        state.observe(&wrong_policy),
        Err(MultiLevelAcceptanceFailure::InvalidObservation {
            reason: AcceptanceObservationError::PolicyMismatch
        })
    ));
    let mut wrong_parameters = valid.clone();
    wrong_parameters.parameters = AcceptancePolicyParameters::Late {
        history_len: 2,
        threshold_index: 1,
    };
    assert!(matches!(
        state.observe(&wrong_parameters),
        Err(MultiLevelAcceptanceFailure::InvalidObservation {
            reason: AcceptanceObservationError::ParametersMismatch
        })
    ));
    let mut failed = valid.clone();
    failed.failure = Some(MultiLevelAcceptanceFailure::InvalidObservation {
        reason: AcceptanceObservationError::ContainsFailure,
    });
    assert!(matches!(
        state.observe(&failed),
        Err(MultiLevelAcceptanceFailure::InvalidObservation {
            reason: AcceptanceObservationError::ContainsFailure
        })
    ));
    let mut stale = valid.clone();
    stale.current = feasible([0, 6, 9]);
    assert!(matches!(
        state.observe(&stale),
        Err(MultiLevelAcceptanceFailure::InvalidObservation {
            reason: AcceptanceObservationError::StaleCurrent
        })
    ));

    state
        .observe(&valid)
        .expect("valid report remains observable");
    let next = state.decide(&candidate, &initial, &candidate);
    assert_eq!(
        next.parameters,
        AcceptancePolicyParameters::Late {
            history_len: 2,
            threshold_index: 1,
        }
    );
}

#[test]
fn synchronizing_restored_current_retains_late_history_and_cursor() {
    let initial = feasible([0, 5, 9]);
    let first = feasible([0, 4, 9]);
    let restored = feasible([0, 5, 7]);
    let next = feasible([0, 3, 9]);
    let mut state = MultiLevelAcceptancePolicyConfig::late(2)
        .state(&initial)
        .expect("state");
    let first_report = state.decide(&initial, &first, &first);
    state.observe(&first_report).expect("first observation");

    state
        .synchronize_current(&restored)
        .expect("restored score is compatible");
    let restored_report = state.decide(&restored, &next, &next);
    assert_eq!(restored_report.current, restored);
    assert_eq!(
        restored_report.parameters,
        AcceptancePolicyParameters::Late {
            history_len: 2,
            threshold_index: 1,
        }
    );
    state
        .observe(&restored_report)
        .expect("post-restore observation");
    assert_eq!(
        state.decide(&next, &initial, &next).parameters,
        AcceptancePolicyParameters::Late {
            history_len: 2,
            threshold_index: 0,
        }
    );

    let invalid = evaluated([0, 5, 7], EvaluationStatus::ModelInfeasible);
    assert!(matches!(
        state.synchronize_current(&invalid),
        Err(MultiLevelAcceptanceFailure::InvalidStatus {
            role: AcceptanceScoreRole::Current,
            ..
        })
    ));
    let other_schema =
        ScoreSchema::new("other", 1, ["hard", "quality", "aesthetic"]).expect("other schema");
    let mismatch = MultiLevelScore::from_values(other_schema, [0, 5, 7])
        .expect("score")
        .evaluated(EvaluationStatus::ModelFeasible);
    assert!(matches!(
        state.synchronize_current(&mismatch),
        Err(MultiLevelAcceptanceFailure::SchemaMismatch {
            role: AcceptanceScoreRole::Current,
            ..
        })
    ));
}
