// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Schema-driven normalized score fixtures shared by integration tests.

#![allow(
    clippy::duplicate_mod,
    clippy::expect_used,
    dead_code,
    unreachable_pub,
    reason = "path-imported tests share static schemas that are valid by construction"
)]

use constraint_solver_core::{EvaluatedScore, EvaluationStatus, MultiLevelScore, ScoreSchema};

/// Builds a model-feasible score with the fixed normalized two-level test schema.
pub fn normalized_score(hard: i64, soft: i64) -> EvaluatedScore {
    normalized_score_with_status(hard, soft, EvaluationStatus::ModelFeasible)
}

/// Builds a score with an explicit model-evaluation status.
pub fn normalized_score_with_status(
    hard: i64,
    soft: i64,
    status: EvaluationStatus,
) -> EvaluatedScore {
    let schema = ScoreSchema::new(
        "constraint-solver:test-normalized-score",
        1,
        ["hard", "soft"],
    )
    .expect("normalized test schema should be valid");
    MultiLevelScore::from_values(schema, [hard, soft])
        .expect("normalized score should match schema")
        .evaluated(status)
}
