// Copyright 2025 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Public multi-level acceptance policy contracts.

#![allow(
    clippy::expect_used,
    reason = "contract fixtures fail loudly when their static schemas are invalid"
)]

use constraint_solver_core::{
    AcceptanceOutcome, AcceptanceReason, EvaluatedScore, EvaluationStatus,
    MultiLevelAcceptanceFailure, MultiLevelAcceptancePolicyConfig, MultiLevelScore, ScoreSchema,
};

fn score(values: &[i64]) -> EvaluatedScore {
    MultiLevelScore::from_values(
        ScoreSchema::new(
            "acceptance-policy-contract",
            1,
            ["required", "quality", "cost"],
        )
        .expect("static acceptance schema is valid"),
        values.iter().copied(),
    )
    .expect("fixture values match schema")
    .evaluated(EvaluationStatus::ModelFeasible)
}

#[test]
fn greedy_uses_all_levels_lexicographically() {
    let current = score(&[0, 4, 9]);
    let candidate = score(&[0, 4, 8]);
    let policy = MultiLevelAcceptancePolicyConfig::greedy()
        .state(&current)
        .expect("model-feasible initial score");

    let report = policy.decide(&current, &candidate, &current);

    assert_eq!(report.outcome, AcceptanceOutcome::AcceptedImprovement);
    assert_eq!(report.reason, AcceptanceReason::ImprovesCurrent);
}

#[test]
fn not_worse_accepts_equal_values() {
    let current = score(&[0, 4, 9]);
    let policy = MultiLevelAcceptancePolicyConfig::not_worse()
        .state(&current)
        .expect("model-feasible initial score");

    let report = policy.decide(&current, &current, &current);

    assert_eq!(report.outcome, AcceptanceOutcome::AcceptedNonImprovement);
    assert_eq!(report.reason, AcceptanceReason::EqualsCurrent);
}

#[test]
fn late_acceptance_observes_only_accepted_reports() {
    let initial = score(&[0, 4, 9]);
    let candidate = score(&[0, 3, 10]);
    let mut policy = MultiLevelAcceptancePolicyConfig::late(2)
        .state(&initial)
        .expect("model-feasible initial score");
    let report = policy.decide(&initial, &candidate, &initial);

    assert!(report.accepted(), "initial late threshold admits candidate");
    assert!(
        policy.observe(&report).is_ok(),
        "fresh report is observable"
    );
}

#[test]
fn policy_rejects_mismatched_candidate_schema_with_typed_role() {
    let initial = score(&[0, 4, 9]);
    let candidate = MultiLevelScore::from_values(
        ScoreSchema::new("other", 1, ["required", "quality", "cost"])
            .expect("static alternate schema is valid"),
        [0, 3, 9],
    )
    .expect("fixture values match schema")
    .evaluated(EvaluationStatus::ModelFeasible);
    let policy = MultiLevelAcceptancePolicyConfig::greedy()
        .state(&initial)
        .expect("model-feasible initial score");

    let report = policy.decide(&initial, &candidate, &initial);

    assert!(matches!(
        report.failure,
        Some(MultiLevelAcceptanceFailure::SchemaMismatch { .. })
    ));
}
