// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use std::collections::BTreeMap;

use crate::{
    AcceptanceObservationError, AcceptanceOutcome, AcceptancePolicyParameters, AcceptanceReason,
    AcceptanceScoreRole, EvaluationStatus, MultiLevelAcceptanceFailure,
    MultiLevelAcceptancePolicyConfig, MultiLevelAcceptanceThresholds, MultiLevelScore,
    ScoreArithmeticError, ScoreLevelId, ScoreSchema,
};

use super::{MULTI_LEVEL_ACCEPTANCE_REPORT_SCHEMA_VERSION, MultiLevelAcceptanceReportField};

fn schema(name: &str) -> ScoreSchema {
    ScoreSchema::new(name, 1, ["cost"]).expect("schema")
}

fn score(name: &str, value: i64) -> crate::EvaluatedScore {
    MultiLevelScore::from_values(schema(name), [value])
        .expect("score")
        .evaluated(EvaluationStatus::ModelFeasible)
}

#[test]
fn validates_real_policy_reports_across_base_and_threshold_paths() {
    let current = score("acceptance", 10);
    let better = score("acceptance", 9);
    let equal = current.clone();
    let worse = score("acceptance", 11);
    for config in [
        MultiLevelAcceptancePolicyConfig::greedy(),
        MultiLevelAcceptancePolicyConfig::not_worse(),
        MultiLevelAcceptancePolicyConfig::late(2),
    ] {
        let policy = config.state(&current).expect("policy");
        for candidate in [&better, &equal, &worse] {
            policy
                .decide(&current, candidate, &current)
                .validate()
                .expect("real base report");
        }
    }

    let thresholds = MultiLevelAcceptanceThresholds::new(
        current.score.schema(),
        BTreeMap::from([(ScoreLevelId::from("cost"), 1)]),
    )
    .expect("thresholds");
    MultiLevelAcceptancePolicyConfig::not_worse()
        .state(&current)
        .expect("policy")
        .decide_with_thresholds(&current, &worse, &current, Some(&thresholds))
        .validate()
        .expect("threshold-assisted report");
}

#[test]
fn validates_real_schema_and_arithmetic_failures() {
    let current = score("expected", 10);
    let mismatched = score("actual", 11);
    let mismatch = MultiLevelAcceptancePolicyConfig::greedy()
        .state(&current)
        .expect("policy")
        .decide(&current, &mismatched, &current);
    mismatch
        .validate()
        .expect("typed candidate schema mismatch");

    let low = score("overflow", i64::MIN);
    let high = score("overflow", i64::MAX);
    let thresholds = MultiLevelAcceptanceThresholds::new(
        low.score.schema(),
        BTreeMap::from([(ScoreLevelId::from("cost"), 0)]),
    )
    .expect("thresholds");
    let arithmetic = MultiLevelAcceptancePolicyConfig::greedy()
        .state(&low)
        .expect("policy")
        .decide_with_thresholds(&low, &high, &low, Some(&thresholds));
    arithmetic.validate().expect("typed arithmetic failure");
}

#[test]
fn validates_every_producer_decision_failure_family() {
    let current = score("failure-families", 10);
    let mismatched = score("other-schema", 11);
    let policy = MultiLevelAcceptancePolicyConfig::greedy()
        .state(&current)
        .expect("policy");
    for (decision_current, candidate, best) in [
        (&mismatched, &current, &current),
        (&current, &mismatched, &current),
        (&current, &current, &mismatched),
    ] {
        policy
            .decide(decision_current, candidate, best)
            .validate()
            .expect("visible schema failure");
    }

    let infeasible = current
        .score
        .clone()
        .evaluated(EvaluationStatus::ModelInfeasible);
    policy
        .decide(&current, &infeasible, &current)
        .validate()
        .expect("visible status failure");

    let foreign_thresholds = MultiLevelAcceptanceThresholds::new(
        mismatched.score.schema(),
        BTreeMap::from([(ScoreLevelId::from("cost"), 1)]),
    )
    .expect("thresholds");
    policy
        .decide_with_thresholds(&current, &current, &current, Some(&foreign_thresholds))
        .validate()
        .expect("threshold schema failure");

    let mut late_threshold = MultiLevelAcceptancePolicyConfig::late(2)
        .state(&current)
        .expect("late policy")
        .decide(&current, &current, &current);
    late_threshold.outcome = AcceptanceOutcome::Rejected;
    late_threshold.reason = AcceptanceReason::InvalidScoreEvidence;
    late_threshold.failure = Some(MultiLevelAcceptanceFailure::SchemaMismatch {
        role: AcceptanceScoreRole::LateThreshold,
        expected: current.score.schema().identity().clone(),
        actual: mismatched.score.schema().identity().clone(),
    });
    late_threshold
        .validate()
        .expect("late threshold schema failure");
}

#[test]
fn public_acceptance_error_enum_covers_every_closed_field() {
    use super::MultiLevelAcceptanceReportValidationError as Error;

    for (error, field) in [
        (
            Error::SchemaVersion,
            MultiLevelAcceptanceReportField::SchemaVersion,
        ),
        (
            Error::PolicyParameters,
            MultiLevelAcceptanceReportField::PolicyParameters,
        ),
        (
            Error::LateParameters,
            MultiLevelAcceptanceReportField::LateParameters,
        ),
        (
            Error::ScoreSchemas,
            MultiLevelAcceptanceReportField::ScoreSchemas,
        ),
        (
            Error::ScoreStatus,
            MultiLevelAcceptanceReportField::ScoreStatus,
        ),
        (
            Error::Deterioration,
            MultiLevelAcceptanceReportField::Deterioration,
        ),
        (Error::Decision, MultiLevelAcceptanceReportField::Decision),
        (Error::Failure, MultiLevelAcceptanceReportField::Failure),
    ] {
        assert_eq!(error.field(), field);
    }
}

#[test]
fn rejects_mutated_schema_parameters_decision_and_failure_shapes() {
    let current = score("mutations", 10);
    let policy = MultiLevelAcceptancePolicyConfig::not_worse()
        .state(&current)
        .expect("policy");
    let valid = policy.decide(&current, &current, &current);

    let mut stale_schema = valid.clone();
    stale_schema.schema_version = MULTI_LEVEL_ACCEPTANCE_REPORT_SCHEMA_VERSION + 1;
    assert_eq!(
        stale_schema.validate().expect_err("schema").field(),
        MultiLevelAcceptanceReportField::SchemaVersion
    );

    let mut parameters = valid.clone();
    parameters.parameters = AcceptancePolicyParameters::Greedy;
    assert_eq!(
        parameters.validate().expect_err("parameters").field(),
        MultiLevelAcceptanceReportField::PolicyParameters
    );

    let mut decision = valid.clone();
    decision.outcome = AcceptanceOutcome::Rejected;
    decision.reason = AcceptanceReason::StrictlyWorseThanCurrent;
    assert_eq!(
        decision.validate().expect_err("decision").field(),
        MultiLevelAcceptanceReportField::Decision
    );

    let mut observation_failure = valid;
    observation_failure.outcome = AcceptanceOutcome::Rejected;
    observation_failure.reason = AcceptanceReason::InvalidScoreEvidence;
    observation_failure.failure = Some(MultiLevelAcceptanceFailure::InvalidObservation {
        reason: AcceptanceObservationError::StaleCurrent,
    });
    assert_eq!(
        observation_failure.validate().expect_err("failure").field(),
        MultiLevelAcceptanceReportField::Failure
    );
}

#[test]
fn rejects_impossible_threshold_matrix_and_exact_deterioration_mutations() {
    let current = score("threshold-matrix", 10);
    let equal = current.clone();
    let better = score("threshold-matrix", 9);
    let worse = score("threshold-matrix", 11);
    for (config, candidate) in [
        (MultiLevelAcceptancePolicyConfig::greedy(), &better),
        (MultiLevelAcceptancePolicyConfig::not_worse(), &equal),
        (MultiLevelAcceptancePolicyConfig::late(2), &better),
    ] {
        let mut report = config
            .state(&current)
            .expect("policy")
            .decide(&current, candidate, &current);
        report.outcome = AcceptanceOutcome::AcceptedNonImprovement;
        report.reason = AcceptanceReason::WithinPerLevelThresholds;
        report.deterioration = Some(vec![0]);
        assert_eq!(
            report
                .validate()
                .expect_err("impossible threshold path")
                .field(),
            MultiLevelAcceptanceReportField::Decision
        );
    }

    let thresholds = MultiLevelAcceptanceThresholds::new(
        current.score.schema(),
        BTreeMap::from([(ScoreLevelId::from("cost"), 1)]),
    )
    .expect("thresholds");
    let mut report = MultiLevelAcceptancePolicyConfig::not_worse()
        .state(&current)
        .expect("policy")
        .decide_with_thresholds(&current, &worse, &current, Some(&thresholds));
    report.deterioration = Some(vec![0]);
    assert_eq!(
        report
            .validate()
            .expect_err("inexact deterioration")
            .field(),
        MultiLevelAcceptanceReportField::Deterioration
    );
}

#[test]
fn rejects_fabricated_status_schema_threshold_and_arithmetic_failures() {
    let current = score("failure-mutations", 10);
    let policy = MultiLevelAcceptancePolicyConfig::greedy()
        .state(&current)
        .expect("policy");
    let valid = policy.decide(&current, &current, &current);

    let mut invalid_status = valid.clone();
    invalid_status.outcome = AcceptanceOutcome::Rejected;
    invalid_status.reason = AcceptanceReason::InvalidScoreEvidence;
    invalid_status.failure = Some(MultiLevelAcceptanceFailure::InvalidStatus {
        role: AcceptanceScoreRole::Candidate,
        actual: EvaluationStatus::ModelFeasible,
    });
    assert_eq!(
        invalid_status
            .validate()
            .expect_err("feasible status failure")
            .field(),
        MultiLevelAcceptanceReportField::Failure
    );

    let identity = current.score.schema().identity().clone();
    let mut same_schema = valid.clone();
    same_schema.outcome = AcceptanceOutcome::Rejected;
    same_schema.reason = AcceptanceReason::InvalidScoreEvidence;
    same_schema.failure = Some(MultiLevelAcceptanceFailure::SchemaMismatch {
        role: AcceptanceScoreRole::Best,
        expected: identity.clone(),
        actual: identity.clone(),
    });
    assert_eq!(
        same_schema
            .validate()
            .expect_err("equal schema mismatch")
            .field(),
        MultiLevelAcceptanceReportField::ScoreSchemas
    );

    let mut threshold_schema = valid;
    threshold_schema.outcome = AcceptanceOutcome::Rejected;
    threshold_schema.reason = AcceptanceReason::InvalidScoreEvidence;
    threshold_schema.failure = Some(MultiLevelAcceptanceFailure::ThresholdSchemaMismatch {
        expected: identity.clone(),
        actual: identity,
    });
    assert_eq!(
        threshold_schema
            .validate()
            .expect_err("equal threshold schema")
            .field(),
        MultiLevelAcceptanceReportField::Failure
    );

    let low = score("arithmetic-mutation", i64::MIN);
    let high = score("arithmetic-mutation", i64::MAX);
    let thresholds = MultiLevelAcceptanceThresholds::new(
        low.score.schema(),
        BTreeMap::from([(ScoreLevelId::from("cost"), 0)]),
    )
    .expect("thresholds");
    let mut arithmetic = MultiLevelAcceptancePolicyConfig::greedy()
        .state(&low)
        .expect("policy")
        .decide_with_thresholds(&low, &high, &low, Some(&thresholds));
    arithmetic.failure = Some(MultiLevelAcceptanceFailure::Arithmetic {
        reference: AcceptanceScoreRole::Current,
        error: ScoreArithmeticError::SchemaMismatch,
    });
    assert_eq!(
        arithmetic
            .validate()
            .expect_err("wrong arithmetic error")
            .field(),
        MultiLevelAcceptanceReportField::Failure
    );
}

#[test]
fn rejects_late_bounds_and_unreported_infeasible_scores() {
    let current = score("late-mutations", 10);
    let mut late = MultiLevelAcceptancePolicyConfig::late(2)
        .state(&current)
        .expect("policy")
        .decide(&current, &current, &current);
    late.parameters = AcceptancePolicyParameters::Late {
        history_len: 0,
        threshold_index: 0,
    };
    assert_eq!(
        late.validate().expect_err("empty late history").field(),
        MultiLevelAcceptanceReportField::LateParameters
    );

    let mut status = MultiLevelAcceptancePolicyConfig::greedy()
        .state(&current)
        .expect("policy")
        .decide(&current, &current, &current);
    status.candidate.status = EvaluationStatus::ModelInfeasible;
    assert_eq!(
        status.validate().expect_err("unreported status").field(),
        MultiLevelAcceptanceReportField::ScoreStatus
    );
}

#[test]
fn failure_family_respects_visible_status_precedence() {
    let current = score("failure-precedence", 10);
    let foreign = score("foreign-precedence", 11);
    let infeasible = current
        .score
        .clone()
        .evaluated(EvaluationStatus::ModelInfeasible);
    let policy = MultiLevelAcceptancePolicyConfig::greedy()
        .state(&current)
        .expect("policy");

    let mut schema = policy.decide(&current, &foreign, &current);
    schema.candidate.status = EvaluationStatus::ModelInfeasible;
    assert_eq!(
        schema
            .validate()
            .expect_err("status precedes schema")
            .field(),
        MultiLevelAcceptanceReportField::Failure
    );

    let mut threshold = policy.decide(&current, &current, &current);
    threshold.candidate = infeasible.clone();
    threshold.outcome = AcceptanceOutcome::Rejected;
    threshold.reason = AcceptanceReason::InvalidScoreEvidence;
    threshold.failure = Some(MultiLevelAcceptanceFailure::ThresholdSchemaMismatch {
        expected: current.score.schema().identity().clone(),
        actual: foreign.score.schema().identity().clone(),
    });
    assert_eq!(
        threshold
            .validate()
            .expect_err("status precedes threshold schema")
            .field(),
        MultiLevelAcceptanceReportField::Failure
    );

    let mut arithmetic = policy.decide(&current, &current, &current);
    arithmetic.candidate = infeasible.clone();
    arithmetic.outcome = AcceptanceOutcome::Rejected;
    arithmetic.reason = AcceptanceReason::NotStrictlyBetterThanCurrent;
    arithmetic.failure = Some(MultiLevelAcceptanceFailure::Arithmetic {
        reference: AcceptanceScoreRole::Current,
        error: ScoreArithmeticError::DeltaOverflow {
            level_id: ScoreLevelId::from("cost"),
        },
    });
    assert_eq!(
        arithmetic
            .validate()
            .expect_err("status precedes arithmetic")
            .field(),
        MultiLevelAcceptanceReportField::Failure
    );

    let ordered = policy.decide(&infeasible, &infeasible, &infeasible);
    assert!(matches!(
        ordered.failure,
        Some(MultiLevelAcceptanceFailure::InvalidStatus {
            role: AcceptanceScoreRole::Current,
            ..
        })
    ));
    ordered.validate().expect("first invalid visible role");

    let mut impossible_late_role = policy.decide(&current, &current, &current);
    impossible_late_role.reason = AcceptanceReason::InvalidScoreEvidence;
    impossible_late_role.deterioration = None;
    impossible_late_role.failure = Some(MultiLevelAcceptanceFailure::InvalidStatus {
        role: AcceptanceScoreRole::LateThreshold,
        actual: EvaluationStatus::ModelInfeasible,
    });
    assert_eq!(
        impossible_late_role
            .validate()
            .expect_err("greedy has no late-threshold score role")
            .field(),
        MultiLevelAcceptanceReportField::Failure
    );
}
