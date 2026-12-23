// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Whole-cause transport and producer-capability negative controls.

use super::*;

fn cause() -> crate::CandidateSelectionRepairAssemblyError {
    crate::CandidateSelectionRepairAssemblyError::MissingFrozenCandidate {
        item: crate::EntityId::from("item:refusal-control"),
        candidate: crate::EntityId::from("candidate:outside-domain"),
    }
}

#[test]
fn refusal_reader_preserves_the_whole_original_diagnostic() {
    let original = cause();
    let expected = serde_json::to_value(evidence_sink::Diagnostic::of((), &original))
        .expect("serialize owning diagnostic");
    let refusal = DeclaredTrialRefusal::from_cause(original)
        .expect("capturable cause")
        .into_evidence();
    let encoded = serde_json::to_value(&refusal).expect("serialize refusal");
    assert_eq!(encoded, expected);
    let decoded: TrialRefusalEvidence =
        serde_json::from_value(encoded).expect("reader decodes the complete diagnostic");
    assert_eq!(decoded, refusal);
    assert_eq!(decoded.evidence().operands(), refusal.evidence().operands());
}

#[test]
fn refusal_reader_rejects_partial_or_extended_diagnostic_envelopes() {
    let refusal = DeclaredTrialRefusal::from_cause(cause())
        .expect("capturable cause")
        .into_evidence();
    let original = serde_json::to_value(refusal).expect("serialize refusal");
    for key in ["code", "class", "subject", "evidence"] {
        let mut missing = original.clone();
        missing
            .as_object_mut()
            .expect("diagnostic object")
            .remove(key);
        let error = serde_json::from_value::<TrialRefusalEvidence>(missing)
            .expect_err("each diagnostic field is required");
        assert_eq!(error.classify(), serde_json::error::Category::Data);
        assert_eq!(error.to_string(), format!("missing field `{key}`"));
    }
    let mut extended = original;
    extended["candidate_score"] = serde_json::json!({"counterfeit": true});
    let error = serde_json::from_value::<TrialRefusalEvidence>(extended)
        .expect_err("a diagnostic cannot carry a second candidate-score payload");
    assert_eq!(error.classify(), serde_json::error::Category::Data);
    assert_eq!(
        error.to_string(),
        "unknown field `candidate_score`, expected one of `code`, `class`, `subject`, `evidence`"
    );
}

struct UncapturableCause;

impl FailureCause for UncapturableCause {
    type Kind = <crate::CandidateSelectionRepairAssemblyError as FailureCause>::Kind;

    fn kind(&self) -> Self::Kind {
        cause().kind()
    }
}

impl Serialize for UncapturableCause {
    fn serialize<S: serde::Serializer>(&self, _serializer: S) -> Result<S::Ok, S::Error> {
        Err(serde::ser::Error::custom("deliberate capture failure"))
    }
}

#[test]
fn uncapturable_refusal_is_fatal_and_cannot_be_decoded_as_recoverable() {
    let capture_error = crate::ObjectiveObservationCaptureError::trial_refused(UncapturableCause);
    let crate::ObjectiveObservationCaptureError::TypedEvaluationFailed(failure) = capture_error
    else {
        panic!("a lost cause must never authorize recovery");
    };
    assert!(failure.evidence().operands().is_none());
    assert_eq!(
        failure.evidence().failure(),
        Some(evidence_sink::CaptureFailure::UnrepresentableData)
    );
    let encoded = serde_json::to_value(failure).expect("serialize explicit fatal capture failure");
    let error = serde_json::from_value::<TrialRefusalEvidence>(encoded)
        .expect_err("an uncapturable cause cannot authorize recoverable refusal");
    assert_eq!(error.classify(), serde_json::error::Category::Data);
    assert_eq!(
        error.to_string(),
        "a recoverable trial refusal requires the complete captured cause"
    );
}

#[test]
fn closed_measurement_rejects_refusal_with_a_second_measured_arm() {
    let refusal = DeclaredTrialRefusal::from_cause(cause())
        .expect("capturable cause")
        .into_evidence();
    let encoded = serde_json::json!({"refused": refusal, "evaluated": 42_u32});
    let error = serde_json::from_value::<TrialMeasurement<u32>>(encoded)
        .expect_err("a trial cannot be refused and measured at the same time");
    assert_eq!(error.classify(), serde_json::error::Category::Data);
    assert_eq!(
        error.to_string(),
        "invalid value: map, expected map with a single key"
    );
}
