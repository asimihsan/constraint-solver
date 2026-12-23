// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::panic,
    reason = "Contract tests use explicit panic branches for unexpected setup failures."
)]

//! Numeric encoding contract tests.

use constraint_solver_core::{
    CandidateRef, LoweringEvidence, ModelBuilder, ModelSourceId, NumericEncoding,
    NumericEncodingErrorKind, NumericRoundingMode, NumericScale, NumericSignPolicy,
    NumericTolerance, NumericUnit,
};

fn route_cost_encoding() -> NumericEncoding {
    let Ok(scale) = NumericScale::multiplier(1_000) else {
        panic!("positive scale should be valid");
    };
    NumericEncoding::new("route:proof-cost", "px", scale)
        .with_rounding(NumericRoundingMode::NearestTiesToEven)
        .with_sign_policy(NumericSignPolicy::NonNegative)
}

#[test]
fn numeric_encoder_records_policy_and_rounds_measurements() {
    let encoding = route_cost_encoding();
    let Ok(measurement) = encoding.encode_f64("source:route-length", 1.234) else {
        panic!("expected finite non-negative route cost to encode");
    };

    assert_eq!(measurement.value(), 1_234);
    assert_eq!(measurement.evidence().encoding.as_str(), "route:proof-cost");
    assert_eq!(
        measurement.evidence().source_id,
        ModelSourceId::from("source:route-length")
    );
    assert_eq!(measurement.evidence().unit, NumericUnit::from("px"));
    assert_eq!(
        measurement.evidence().rounding,
        NumericRoundingMode::NearestTiesToEven
    );
}

#[test]
fn numeric_encoder_rejects_nonfinite_lossy_sign_and_overflow_inputs() {
    let exact = NumericEncoding::new(
        "exact",
        "px",
        NumericScale::multiplier(10).expect("positive scale should be valid"),
    );
    let non_negative = exact
        .clone()
        .with_sign_policy(NumericSignPolicy::NonNegative);
    let tolerant = exact
        .clone()
        .with_tolerance(NumericTolerance::scaled_units(1, 2).expect("positive denominator"));

    assert_eq!(
        exact
            .encode_f64("source:nan", f64::NAN)
            .expect_err("NaN should be rejected")
            .kind,
        NumericEncodingErrorKind::NonFinite
    );
    assert_eq!(
        exact
            .encode_f64("source:lossy", 0.11)
            .expect_err("exact scaled fractional value should be rejected")
            .kind,
        NumericEncodingErrorKind::LossyConversion
    );
    assert_eq!(
        non_negative
            .encode_f64("source:negative", -1.0)
            .expect_err("negative value should violate non-negative policy")
            .kind,
        NumericEncodingErrorKind::UnsupportedSign
    );
    assert_eq!(
        exact
            .encode_f64("source:overflow", f64::MAX)
            .expect_err("huge finite value should overflow i64 encoding")
            .kind,
        NumericEncodingErrorKind::Overflow
    );

    let Ok(encoded) = tolerant.encode_f64("source:tolerant", 0.11) else {
        panic!("tolerance should allow near-integral scaled value");
    };
    assert_eq!(encoded.value(), 1);
}

#[test]
fn encoded_measurements_flow_into_model_and_lowering_evidence() {
    let encoding = route_cost_encoding();
    let Ok(label_cost) = encoding.encode_f64("source:label-cost", 2.5) else {
        panic!("expected label cost to encode");
    };
    let mut builder = ModelBuilder::new("encoded-choice");
    builder
        .add_choice_item("label", ["north", "south"])
        .add_exact_one("label")
        .add_encoded_candidate_cost(
            CandidateRef::new("label", "south"),
            label_cost,
            1,
            "encoded label placement cost",
        );

    let Ok(model) = builder.finish() else {
        panic!("expected encoded model to validate");
    };
    assert_eq!(model.numeric_evidence.len(), 1);
    let Ok(lowering) = model.lower_to_candidate_selection_problem() else {
        panic!("expected encoded candidate model to lower");
    };

    assert_eq!(lowering.problem.costs[0].value, 2_500);
    assert!(lowering.report.evidence.iter().any(|lowering_evidence| {
        matches!(
            lowering_evidence,
            LoweringEvidence::NumericEncoded { evidence }
                if evidence.source_id == ModelSourceId::from("source:label-cost")
        )
    }));
}
