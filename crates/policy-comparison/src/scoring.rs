// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Static two-level (violations, objective) comparison score helpers.

use constraint_solver_core::{EvaluatedScore, EvaluationStatus, MultiLevelScore, ScoreSchema};

/// Builds the static two-level (violations, objective) comparison schema.
#[expect(
    clippy::expect_used,
    reason = "comparison score schemas are static and fail loudly if their contract breaks"
)]
#[must_use]
pub fn comparison_schema(name: &str) -> ScoreSchema {
    ScoreSchema::new(
        format!("policy-comparison:{name}"),
        1,
        ["violations", "objective"],
    )
    .expect("static comparison schema is valid")
}

/// Evaluates a (violations, objective) pair against a comparison schema.
#[expect(
    clippy::expect_used,
    reason = "comparison scores always carry exactly the schema's two levels"
)]
#[must_use]
pub fn comparison_score(schema: &ScoreSchema, violations: i64, objective: i64) -> EvaluatedScore {
    MultiLevelScore::from_values(schema.clone(), [violations, objective])
        .expect("comparison score matches its static two-level schema")
        .evaluated(EvaluationStatus::ModelFeasible)
}
