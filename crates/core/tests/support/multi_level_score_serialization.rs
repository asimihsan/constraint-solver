// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::expect_used,
    unreachable_pub,
    reason = "canonical fixtures fail loudly when their static schema contract is invalid"
)]

use constraint_solver_core::{
    EvaluatedScore, EvaluationStatus, MultiLevelScore, MultiLevelScoreTerm, ScoreSchema,
};
use serde::Serialize;

pub const CANONICAL_FIXTURE_SCHEMA_VERSION: u32 = 1;
pub const CANONICAL_FIXTURE_BYTES: &[u8] =
    br#"{"schema_version":1,"two_level":{"score":{"schema":{"identity":{"name":"canonical-two-level","version":1,"levels":["hard_failures","soft_cost"]}},"values":[2,17],"terms":[]},"status":"model_infeasible"},"three_level":{"score":{"schema":{"identity":{"name":"canonical-three-level","version":1,"levels":["regressions","hard_failures","soft_cost"]}},"values":[1,6,41],"terms":[{"key":"regression-count","level_id":"regressions","weight":1,"value":1,"description":"one semantic regression"},{"key":"hard-failure-count","level_id":"hard_failures","weight":2,"value":3,"description":"three failures weighted by two"},{"key":"layout-cost","level_id":"soft_cost","weight":1,"value":41,"description":"layout objective"}]},"status":"model_feasible"}}"#;

#[derive(Serialize)]
struct CanonicalScoreFixtures {
    schema_version: u32,
    two_level: EvaluatedScore,
    three_level: EvaluatedScore,
}

pub fn canonical_fixture_bytes() -> Vec<u8> {
    let two_level_schema =
        ScoreSchema::new("canonical-two-level", 1, ["hard_failures", "soft_cost"])
            .expect("fixture schema is valid");
    let two_level = MultiLevelScore::from_values(two_level_schema, [2, 17])
        .expect("fixture values match schema")
        .evaluated(EvaluationStatus::ModelInfeasible);

    let three_level_schema = ScoreSchema::new(
        "canonical-three-level",
        1,
        ["regressions", "hard_failures", "soft_cost"],
    )
    .expect("fixture schema is valid");
    let three_level = MultiLevelScore::from_terms(
        three_level_schema,
        vec![
            MultiLevelScoreTerm::new(
                "regression-count",
                "regressions",
                1,
                1,
                "one semantic regression",
            ),
            MultiLevelScoreTerm::new(
                "hard-failure-count",
                "hard_failures",
                2,
                3,
                "three failures weighted by two",
            ),
            MultiLevelScoreTerm::new("layout-cost", "soft_cost", 1, 41, "layout objective"),
        ],
    )
    .expect("fixture terms match schema")
    .evaluated(EvaluationStatus::ModelFeasible);

    serde_json::to_vec(&CanonicalScoreFixtures {
        schema_version: CANONICAL_FIXTURE_SCHEMA_VERSION,
        two_level,
        three_level,
    })
    .expect("canonical fixture serializes")
}
