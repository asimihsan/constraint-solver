// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Model-only wire controls for the passive parts of an exploration probe.

#![cfg(not(target_arch = "wasm32"))]

use constraint_solver_model::{
    EvaluationStatus, LnsExplorationProbeOutcome, LnsExplorationSequenceKey,
    LnsExplorationSequenceStepKey, MultiLevelScore, SCORE_DELTA_SCHEMA_VERSION, ScoreDelta,
    ScoreDeltaValidationError, ScoreSchema, ScoreValidationError,
};

#[test]
fn score_delta_producer_and_model_reader_use_the_established_wire() {
    let schema = ScoreSchema::new(
        "constraint-solver:test-normalized-score",
        1,
        ["hard", "soft"],
    )
    .expect("valid normalized schema");
    let before = MultiLevelScore::from_values(schema.clone(), [1, 2])
        .expect("valid before score")
        .evaluated(EvaluationStatus::ModelFeasible);
    let after = MultiLevelScore::from_values(schema, [0, 7])
        .expect("valid after score")
        .evaluated(EvaluationStatus::ModelFeasible);
    let delta = ScoreDelta::between(&before, &after).expect("same schema");
    assert_eq!(delta.schema_version, SCORE_DELTA_SCHEMA_VERSION);
    assert!(delta.is_improvement());
    assert!(!delta.is_regression());

    let wire = concat!(
        r#"{"schema_version":2,"schema":{"name":"constraint-solver:test-normalized-score","#,
        r#""version":1,"levels":["hard","soft"]},"values":[-1,5]}"#,
    );
    assert_eq!(serde_json::to_string(&delta).expect("serialize"), wire);
    assert_eq!(
        serde_json::from_str::<ScoreDelta>(wire).expect("decode"),
        delta
    );

    let stale = wire.replace(r#""schema_version":2"#, r#""schema_version":1"#);
    let cause = ScoreDeltaValidationError::UnsupportedVersion {
        expected: SCORE_DELTA_SCHEMA_VERSION,
        actual: 1,
    };
    let error = serde_json::from_str::<ScoreDelta>(&stale).expect_err("reject stale version");
    assert!(error.to_string().contains(&cause.to_string()));
    let wrong_arity = wire.replace("[-1,5]", "[-1]");
    let arity_cause =
        ScoreDeltaValidationError::InvalidScore(ScoreValidationError::ArityMismatch {
            expected: 2,
            actual: 1,
        });
    let arity_error =
        serde_json::from_str::<ScoreDelta>(&wrong_arity).expect_err("reject wrong score arity");
    assert!(arity_error.to_string().contains(&arity_cause.to_string()));
}

#[test]
fn ordered_sequence_keys_and_probe_outcomes_round_trip_without_core() {
    use LnsExplorationProbeOutcome::{
        Accepted, BuildFailed, Committed, Infeasible, NoContinuation, Rejected, Timeout,
        Unsupported,
    };

    let key = LnsExplorationSequenceKey {
        steps: vec![
            LnsExplorationSequenceStepKey::new("nudge", 1),
            LnsExplorationSequenceStepKey::new("nudge", 0),
        ],
    };
    let wire = r#"{"steps":[{"identity":"nudge","attempt_index":1},{"identity":"nudge","attempt_index":0}]}"#;
    assert_eq!(serde_json::to_string(&key).expect("serialize"), wire);
    assert_eq!(
        serde_json::from_str::<LnsExplorationSequenceKey>(wire).expect("decode"),
        key
    );

    for (outcome, outcome_wire) in [
        (Committed, r#""committed""#),
        (Accepted, r#""accepted""#),
        (Rejected, r#""rejected""#),
        (BuildFailed, r#""build-failed""#),
        (Infeasible, r#""infeasible""#),
        (Unsupported, r#""unsupported""#),
        (Timeout, r#""timeout""#),
        (NoContinuation, r#""no-continuation""#),
    ] {
        assert_eq!(
            serde_json::to_string(&outcome).expect("serialize"),
            outcome_wire
        );
        assert_eq!(
            serde_json::from_str::<LnsExplorationProbeOutcome>(outcome_wire).expect("decode"),
            outcome
        );
    }
}
