// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Multi-level score contract proofs.

#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::assertions_on_result_states,
    reason = "Contract-test setup failures should stop at the exact invalid fixture."
)]

use std::cmp::Ordering;

use constraint_solver_core::{
    EvaluationStatus, FeatureKey, MultiLevelScore, MultiLevelScoreTerm, ScoreArithmeticError,
    ScoreComparisonError, ScoreLevelId, ScoreSchema, ScoreValidationError,
};

fn schema(levels: &[&str]) -> ScoreSchema {
    ScoreSchema::new("layout", 1, levels.iter().copied()).expect("valid schema")
}

#[test]
fn schema_and_score_validation_reject_malformed_inputs() {
    assert!(matches!(
        ScoreSchema::new("layout", 1, std::iter::empty::<&str>()),
        Err(ScoreValidationError::EmptySchema)
    ));
    assert!(matches!(
        ScoreSchema::new("layout", 1, ["hard", "hard"]),
        Err(ScoreValidationError::DuplicateLevel { .. })
    ));

    let schema = schema(&["hard", "soft"]);
    assert!(matches!(
        MultiLevelScore::from_values(schema.clone(), [0]),
        Err(ScoreValidationError::ArityMismatch { .. })
    ));

    let reversed = vec![
        MultiLevelScoreTerm::new("soft-term", "soft", 1, 2, "soft"),
        MultiLevelScoreTerm::new("hard-term", "hard", 1, 1, "hard"),
    ];
    assert!(matches!(
        MultiLevelScore::from_terms(schema, reversed),
        Err(ScoreValidationError::NonCanonicalTermOrder { .. })
    ));
}

#[test]
fn terms_are_diagnostic_but_authoritatively_derive_values() {
    let schema = schema(&["hard", "soft"]);
    let terms = vec![
        MultiLevelScoreTerm::new("hard-a", "hard", 3, 2, "hard contribution"),
        MultiLevelScoreTerm::new("soft-a", "soft", -2, 4, "soft contribution"),
    ];
    let score = MultiLevelScore::from_terms(schema.clone(), terms).expect("score");
    assert_eq!(score.values(), &[6, -8]);

    let direct = MultiLevelScore::from_values(schema, [6, -8]).expect("direct score");
    assert_eq!(score.compare(&direct), Ok(Ordering::Equal));
    assert_eq!(score, direct, "diagnostic terms do not affect equality");
    assert_eq!(score.cmp_values(&direct), Ok(Ordering::Equal));
}

#[test]
fn checked_arithmetic_reports_overflow_and_schema_mismatch() {
    let schema = schema(&["hard", "soft"]);
    let overflow_term = MultiLevelScoreTerm::new("overflow", "hard", i64::MAX, 2, "overflow");
    assert!(matches!(
        MultiLevelScore::from_terms(schema.clone(), vec![overflow_term]),
        Err(ScoreValidationError::Arithmetic(
            ScoreArithmeticError::TermMultiplicationOverflow { .. }
        ))
    ));

    let score = MultiLevelScore::from_values(schema, [i64::MAX, 0]).expect("score");
    assert!(matches!(
        score.checked_add_thresholds([1, 0]),
        Err(ScoreArithmeticError::ThresholdAdditionOverflow { .. })
    ));
    let other_schema = ScoreSchema::new("layout", 2, ["hard", "soft"]).expect("schema");
    let other = MultiLevelScore::from_values(other_schema, [0, 0]).expect("score");
    assert!(matches!(
        score.compare(&other),
        Err(ScoreComparisonError::SchemaMismatch { .. })
    ));
}

#[test]
fn checked_delta_and_threshold_addition_are_exact() {
    let schema = schema(&["hard", "soft", "aesthetic"]);
    let current = MultiLevelScore::from_values(schema.clone(), [3, 10, -5]).expect("current");
    let candidate = MultiLevelScore::from_values(schema, [2, 14, -8]).expect("candidate");
    assert_eq!(
        candidate.checked_delta_from(&current).expect("delta"),
        vec![-1, 4, -3]
    );
    assert_eq!(
        current.checked_add_thresholds([0, 2, 4]).expect("sum"),
        vec![3, 12, -1]
    );
}

#[test]
fn normalized_two_level_and_adversarial_three_level_ordering_are_lexicographic() {
    let two = schema(&["hard", "soft"]);
    let better = MultiLevelScore::from_values(two.clone(), [0, 9]).expect("better");
    let worse = MultiLevelScore::from_values(two, [1, -100]).expect("worse");
    assert_eq!(better.compare(&worse), Ok(Ordering::Less));

    let three = schema(&["hard", "soft", "aesthetic"]);
    let lexicographically_better =
        MultiLevelScore::from_values(three.clone(), [0, 1, i64::MAX]).expect("score");
    let folded_better = MultiLevelScore::from_values(three, [0, 2, i64::MIN]).expect("score");
    assert_eq!(
        lexicographically_better.compare(&folded_better),
        Ok(Ordering::Less)
    );
    assert!(
        (i128::from(lexicographically_better.values()[1]) * 2
            + i128::from(lexicographically_better.values()[2]))
            > (i128::from(folded_better.values()[1]) * 2 + i128::from(folded_better.values()[2]))
    );
}

#[test]
fn schema_identity_binds_ordered_level_definition() {
    let hard_soft = schema(&["hard", "soft"]);
    let hard_quality = schema(&["hard", "quality"]);
    assert_ne!(hard_soft.identity(), hard_quality.identity());
    let left = MultiLevelScore::from_values(hard_soft, [0, 1]).expect("score");
    let right = MultiLevelScore::from_values(hard_quality, [0, 1]).expect("score");
    assert!(matches!(
        left.compare(&right),
        Err(ScoreComparisonError::SchemaMismatch { .. })
    ));
}

#[test]
fn evaluated_status_is_serialized_beside_score_and_does_not_change_comparison() {
    let schema = schema(&["hard"]);
    let score = MultiLevelScore::from_values(schema, [0]).expect("score");
    let feasible = score.clone().evaluated(EvaluationStatus::ModelFeasible);
    let infeasible = score.evaluated(EvaluationStatus::ModelInfeasible);
    assert_eq!(feasible.compare_score(&infeasible), Ok(Ordering::Equal));
    assert_eq!(
        feasible.require_status(EvaluationStatus::ModelFeasible),
        Ok(())
    );
    assert!(
        feasible
            .require_status(EvaluationStatus::ModelInfeasible)
            .is_err()
    );
}

#[test]
fn deserialization_revalidates_schema_arity_order_and_authoritative_totals() {
    let malformed_schema = serde_json::json!({
        "schema": {"identity": {"name": "layout", "version": 1_u32, "levels": []}},
        "values": [],
        "terms": []
    });
    assert!(serde_json::from_value::<MultiLevelScore>(malformed_schema).is_err());

    let conflicting_totals = serde_json::json!({
        "schema": {
            "identity": {"name": "layout", "version": 1_u32, "levels": ["hard", "soft"]}
        },
        "values": [99_i64, 0_i64],
        "terms": [{
            "key": "violation",
            "level_id": "hard",
            "weight": 1_i64,
            "value": 1_i64,
            "description": "violation"
        }]
    });
    assert!(serde_json::from_value::<MultiLevelScore>(conflicting_totals).is_err());
}

#[test]
fn typed_ids_are_owned_and_serializable() {
    let level = ScoreLevelId::from("hard");
    let feature = FeatureKey::from("violation");
    let term = MultiLevelScoreTerm::new(feature, level.clone(), 1, 1, "violation");
    assert_eq!(term.level_id, level);
}
