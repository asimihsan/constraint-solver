// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Validation contracts for public score-evidence envelopes.

use constraint_solver_core::{
    SCORE_DELTA_SCHEMA_VERSION, SCORE_OBSERVATION_SCHEMA_VERSION, ScoreDelta, ScoreObservation,
};
use serde_json::{Value, json};

fn score_evidence(version: u32) -> Value {
    json!({
        "schema_version": version,
        "schema": {
            "name": "evidence-fixture",
            "version": 1,
            "levels": ["regressions", "soft_cost"]
        },
        "values": [0, -2]
    })
}

#[test]
fn score_delta_deserialization_requires_current_version_and_valid_schema() {
    let delta: ScoreDelta = serde_json::from_value(score_evidence(SCORE_DELTA_SCHEMA_VERSION))
        .expect("current valid score-delta evidence should deserialize");
    assert_eq!(delta.schema_version, SCORE_DELTA_SCHEMA_VERSION);

    let mut unknown_version = score_evidence(SCORE_DELTA_SCHEMA_VERSION + 1);
    drop(serde_json::from_value::<ScoreDelta>(unknown_version.clone()).unwrap_err());
    unknown_version["schema_version"] = json!(SCORE_DELTA_SCHEMA_VERSION);
    unknown_version["schema"]["levels"] = json!(["soft_cost", "soft_cost"]);
    drop(serde_json::from_value::<ScoreDelta>(unknown_version).unwrap_err());

    let mut wrong_arity = score_evidence(SCORE_DELTA_SCHEMA_VERSION);
    wrong_arity["values"] = json!([0_i64]);
    drop(serde_json::from_value::<ScoreDelta>(wrong_arity).unwrap_err());
}

#[test]
fn score_observation_deserialization_requires_current_version_and_valid_schema() {
    let mut value = score_evidence(SCORE_OBSERVATION_SCHEMA_VERSION);
    value["status"] = json!("not_evaluated");
    let observation: ScoreObservation = serde_json::from_value(value.clone())
        .expect("current valid score observation should deserialize");
    assert_eq!(observation.schema_version, SCORE_OBSERVATION_SCHEMA_VERSION);

    value["schema_version"] = json!(SCORE_OBSERVATION_SCHEMA_VERSION + 1);
    drop(serde_json::from_value::<ScoreObservation>(value.clone()).unwrap_err());
    value["schema_version"] = json!(SCORE_OBSERVATION_SCHEMA_VERSION);
    value["schema"]["name"] = json!("");
    drop(serde_json::from_value::<ScoreObservation>(value).unwrap_err());
}
