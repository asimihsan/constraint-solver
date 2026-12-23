// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Complete failure transport controls at the public LNS error boundary.

use constraint_solver_core::{
    CandidateSelectionRepairAssemblyError, DeclaredTrialRefusal, EntityId, LnsRunError,
    ObjectiveObservationCaptureError, ObjectiveRestoreCaptureError, PreLnsExecutionError,
    PreLnsObjectivePrimaryError, PreLnsObjectiveTransactionError,
};
use evidence_schema::FailureCause;
use evidence_sink::Diagnostic;
use serde::{Serialize, Serializer};
use serde_json::{Value, json};

fn cause(item: &str, candidate: &str) -> CandidateSelectionRepairAssemblyError {
    CandidateSelectionRepairAssemblyError::MissingFrozenCandidate {
        item: EntityId::from(item),
        candidate: EntityId::from(candidate),
    }
}

fn captured_diagnostic<C: FailureCause + Serialize>(cause: &C) -> serde_json::Result<Value> {
    serde_json::to_value(Diagnostic::of((), cause))
}

#[test]
fn fatal_objective_capture_retains_the_whole_nested_diagnostic() {
    let original = cause("item:trial", "candidate:unavailable");
    let expected = captured_diagnostic(&original).expect("fixture diagnostic serializes");
    let error = LnsRunError::ObjectiveCapture(
        ObjectiveObservationCaptureError::evaluation_failed_cause(original),
    );

    assert_eq!(
        serde_json::to_value(&error).expect("serialize the whole LNS failure by reference"),
        json!({"ObjectiveCapture": {"TypedEvaluationFailed": expected}}),
        "the LNS wrapper must retain identity, evidence availability, and every cause operand"
    );
}

#[test]
fn pre_lns_transaction_retains_recursive_primary_and_restore_causes() {
    let primary = cause("item:primary", "candidate:primary-missing");
    let restoration = cause("item:restore", "candidate:restore-missing");
    let expected_primary = captured_diagnostic(&primary).expect("primary diagnostic serializes");
    let expected_restoration =
        captured_diagnostic(&restoration).expect("restoration diagnostic serializes");
    let error = LnsRunError::PreLnsExecution(PreLnsExecutionError::ObjectiveTransaction(Box::new(
        PreLnsObjectiveTransactionError {
            primary: PreLnsObjectivePrimaryError::TrialCapture {
                source: Box::new(LnsRunError::ObjectiveCapture(
                    ObjectiveObservationCaptureError::evaluation_failed_cause(primary),
                )),
            },
            restore_verification: Some(ObjectiveRestoreCaptureError::Capture {
                source: ObjectiveObservationCaptureError::evaluation_failed_cause(restoration),
            }),
        },
    )));

    assert_eq!(
        serde_json::to_value(&error).expect("serialize both failures in the whole transaction"),
        json!({
            "PreLnsExecution": {
                "ObjectiveTransaction": {
                    "primary": {
                        "TrialCapture": {
                            "source": {
                                "ObjectiveCapture": {
                                    "TypedEvaluationFailed": expected_primary
                                }
                            }
                        }
                    },
                    "restore_verification": {
                        "Capture": {
                            "source": {"TypedEvaluationFailed": expected_restoration}
                        }
                    }
                }
            }
        }),
        "recursive LNS and compensation wrappers must preserve both distinct whole causes"
    );
}

#[test]
fn failed_trial_rollback_retains_the_original_refusal_and_fatal_restore_cause() {
    let refused = cause("item:refused", "candidate:outside-declared-domain");
    let restoration = cause("item:rollback", "candidate:restore-failed");
    let expected_refusal = captured_diagnostic(&refused).expect("refusal diagnostic serializes");
    let expected_restoration =
        captured_diagnostic(&restoration).expect("restoration diagnostic serializes");
    let error = LnsRunError::TrialRefusalRollback {
        refusal: DeclaredTrialRefusal::from_cause(refused)
            .expect("the complete refusal is capturable"),
        source: ObjectiveRestoreCaptureError::Capture {
            source: ObjectiveObservationCaptureError::evaluation_failed_cause(restoration),
        },
    };

    assert_eq!(
        serde_json::to_value(&error).expect("serialize the whole failed refusal rollback"),
        json!({
            "TrialRefusalRollback": {
                "refusal": expected_refusal,
                "source": {
                    "Capture": {
                        "source": {"TypedEvaluationFailed": expected_restoration}
                    }
                }
            }
        }),
        "fatal rollback transport must not replace the original declaration or its restore failure"
    );
}

struct UncapturableCause;

impl FailureCause for UncapturableCause {
    type Kind = <CandidateSelectionRepairAssemblyError as FailureCause>::Kind;

    fn kind(&self) -> Self::Kind {
        cause("item:uncapturable", "candidate:uncapturable").kind()
    }
}

impl Serialize for UncapturableCause {
    fn serialize<S: Serializer>(&self, _serializer: S) -> Result<S::Ok, S::Error> {
        Err(serde::ser::Error::custom(
            "deliberate fixture capture failure",
        ))
    }
}

#[test]
fn outer_transport_retains_an_uncapturable_cause_as_a_fatal_capture_failure() {
    let expected = captured_diagnostic(&UncapturableCause).expect("capture failure serializes");
    let error = LnsRunError::ObjectiveCapture(ObjectiveObservationCaptureError::trial_refused(
        UncapturableCause,
    ));

    assert!(
        matches!(
            &error,
            LnsRunError::ObjectiveCapture(ObjectiveObservationCaptureError::TypedEvaluationFailed(
                _
            ))
        ),
        "losing the cause must remain fatal rather than authorize refusal recovery"
    );
    assert_eq!(
        serde_json::to_value(&error).expect("serialize the explicit capture failure"),
        json!({"ObjectiveCapture": {"TypedEvaluationFailed": expected}}),
        "the outer wrapper must retain the existing sink's explicit capture-failure evidence"
    );
}

#[test]
fn a_marker_failure_serializes_without_a_fabricated_cause() {
    assert_eq!(
        serde_json::to_value(&LnsRunError::IdentityIntegerOverflow)
            .expect("serialize the whole marker failure"),
        json!("IdentityIntegerOverflow"),
        "an operand-free failure remains the existing typed marker"
    );
}
