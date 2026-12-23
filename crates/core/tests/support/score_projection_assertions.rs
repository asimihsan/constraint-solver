// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::redundant_pub_crate,
    reason = "path-imported test helper is visible only to its integration-test crate"
)]

use constraint_solver_core::{ObservabilityFieldKey, ObservabilityTraceEvent};

pub(crate) fn assert_run_score_projection(trace: &ObservabilityTraceEvent) {
    assert!(
        trace.fields.iter().any(|field| {
            field.key == ObservabilityFieldKey::ScoreRole && field.value.label() == "returned"
        }),
        "returned score role should be projected"
    );
    assert!(
        trace.fields.iter().any(|field| {
            field.key == ObservabilityFieldKey::ScoreEvaluationStatus
                && field.value.label() == "model_feasible"
        }),
        "model-feasible status should be projected"
    );
    let level_values = trace
        .fields
        .iter()
        .filter(|field| field.key == ObservabilityFieldKey::ScoreLevelValue)
        .map(|field| field.value.label())
        .collect::<Vec<_>>();
    assert!(
        level_values.ends_with(&["0".to_owned(), "0".to_owned()]),
        "returned score values should retain canonical schema order"
    );
}
