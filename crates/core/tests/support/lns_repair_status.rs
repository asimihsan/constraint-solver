// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Validated repair-status fixtures for integration tests.

#![allow(
    clippy::expect_used,
    dead_code,
    unreachable_pub,
    reason = "path-imported test helper constructs a fixed valid score schema"
)]

use constraint_solver_core::{
    EntityId, EvaluationStatus, LnsBuiltRepairStatus, LnsRepairStatus, MultiLevelScore,
    RepairSubproblem, ScoreSchema,
};

/// Builds a status through the same subproblem-owned scope constructor as LNS.
pub fn built_status(outcome: LnsBuiltRepairStatus) -> LnsRepairStatus {
    let schema = ScoreSchema::new("constraint-solver:test-repair-scope", 1, ["objective"])
        .expect("repair-scope fixture schema should be valid");
    let score = MultiLevelScore::from_values(schema, [0])
        .expect("repair-scope fixture score should match schema")
        .evaluated(EvaluationStatus::ModelFeasible);
    let subproblem = RepairSubproblem::new(
        "test-repair-scope",
        vec![EntityId::from("entity:free")],
        score,
    );
    LnsRepairStatus::built(&subproblem, outcome)
}
