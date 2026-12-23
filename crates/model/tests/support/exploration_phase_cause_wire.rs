// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Independent wire checks shared by native model and browser WASM tests.

use std::collections::BTreeSet;

use constraint_solver_model::LnsExplorationPhaseValidationError as Cause;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
enum BufferedCapture {
    Refused { cause: Cause },
}

/// Checks each canonical cause in both direct and buffered decoding.
pub(super) fn exercise_wire() {
    let expected = include_str!("exploration_phase_causes.jsonl");
    let mut kinds = BTreeSet::new();
    for line in expected.lines() {
        let decoded: Cause = serde_json::from_str(line).expect("known cause decodes");
        let BufferedCapture::Refused { cause } =
            decode_buffered(line).expect("known nested cause decodes");
        assert_eq!(cause, decoded, "load the same cause under a tagged parent");
        let expected_json: Value = serde_json::from_str(line).expect("fixture is JSON");
        let kind = cause_tag(&decoded);
        assert!(kinds.insert(kind), "repeated cause fixture for {kind}");
        assert_eq!(expected_json["kind"], kind, "preserve the fixture tag");
        match kind {
            "probe-index-order" => assert_eq!(
                decoded.to_string(),
                "probe index 18446744073709551615 is not canonical; expected 4294967296",
                "retain the checked diagnostic with the full-width indices",
            ),
            "duplicate-candidate-id" => assert_eq!(
                decoded.to_string(),
                "probe 4 step 5 repeats candidate duplicate-candidate",
                "retain the contextual diagnostic with the typed candidate ID",
            ),
            "decision-mismatch" => assert_eq!(
                decoded.to_string(),
                "phase decision and committed probe set are inconsistent",
                "retain the fieldless diagnostic",
            ),
            _ => {}
        }
        assert_eq!(
            serde_json::to_string(&decoded).expect("cause encodes as a named object"),
            line,
            "preserve the exact {kind} wire",
        );
        assert_eq!(
            serde_json::to_value(&decoded).expect("cause encodes directly"),
            expected_json,
            "preserve all operands for {kind}",
        );
    }
    assert_eq!(kinds.len(), 23, "exercise every phase cause");
}

/// Checks rejection of malformed and contradictory cause records.
pub(super) fn exercise_invalid_wire() {
    let invalid = [
        r#"{"kind":2,"operands":{"expected":0,"actual":1}}"#,
        r#"{"operands":{"expected":0,"actual":1},"kind":2}"#,
        r#"{"kind":"2","operands":{"expected":0,"actual":1}}"#,
        r#"["probe-index-order",{"expected":0,"actual":1}]"#,
        r#"["attempt-identity",{"probeIndex":0,"stepIndex":1}]"#,
        r#"["decision-mismatch",{}]"#,
        r#"{"kind":"probe-index-order","operands":[0,1]}"#,
        r#"{"kind":"attempt-identity","operands":[0,1]}"#,
        r#"{"kind":"outcome-mismatch","operands":[0]}"#,
        r#"{"kind":"decision-mismatch","operands":[]}"#,
        r#"{"kind":"decision-mismatch","operands":null}"#,
        r#"{"kind":"decision-mismatch"}"#,
        r#"{"kind":"empty-probes","operands":{"decision":{"committed-probe":null}}}"#,
        r#"{"kind":"unexpected-probes","operands":{"decision":{"no-eligible-probes":null}}}"#,
        r#"{"kind":"probe-index-order","operands":{"expected":2,"actual":2}}"#,
        r#"{"kind":"step-index-order","operands":{"probeIndex":0,"expected":2,"actual":2}}"#,
        r#"{"kind":"candidate-count-mismatch","operands":{"probeIndex":0,"stepIndex":1,"count":2,"evaluations":2}}"#,
        r#"{"kind":"attempt-out-of-range","operands":{"probeIndex":0,"stepIndex":1,"attemptIndex":2,"configured":3}}"#,
        r#"{"kind":"candidate-rank-order","operands":{"probeIndex":0,"stepIndex":0,"previous":1,"actual":2}}"#,
        r#"{"kind":"empty-probes","operands":{"decision":"no-eligible-probes"}}"#,
        r#"{"kind":"unexpected-probes","operands":{"decision":"no-accepted-probe"}}"#,
        r#"{"kind":"empty-probes","operands":{"decision":"restore-failed"}}"#,
        r#"{"kind":"unexpected-probes","operands":{"decision":"restore-failed"}}"#,
        r#"{"kind":"unknown","operands":{}}"#,
        r#"{"kind":"probe-index-order","operands":{"expected":0}}"#,
        r#"{"kind":"probe-index-order","operands":{"expected":0,"actual":1,"extra":2}}"#,
        r#"{"kind":"probe-index-order","operands":{"expected":0,"actual":"1"}}"#,
        r#"{"kind":"probe-index-order","operands":{"expected":-1,"actual":1}}"#,
        r#"{"kind":"probe-index-order","operands":{"expected":18446744073709551616,"actual":1}}"#,
        r#"{"kind":"decision-mismatch","operands":{"extra":1}}"#,
        r#"{"kind":"decision-mismatch","operands":{},"extra":1}"#,
        r#"{"kind":"unknown","kind":"decision-mismatch","operands":{}}"#,
        r#"{"kind":"probe-index-order","operands":{"expected":0,"actual":0,"actual":1}}"#,
        r#"{"kind":"probe-index-order","operands":{"expected":0,"actual":0},"operands":{"expected":0,"actual":1}}"#,
        r#"{"kind":"selected-probe-out-of-range","operands":{"index":1,"index":2}}"#,
        r#"{"operands":{"expected":0,"actual":0,"actual":1},"kind":"probe-index-order"}"#,
        r#"{"operands":{"probeIndex":0,"stepIndex":0,"stepIndex":1},"kind":"attempt-identity"}"#,
        r#"{"operands":{"expected":0,"actual":1},"kind":"probe-index-order","kind":"probe-index-order"}"#,
    ];
    for raw in invalid {
        assert!(
            serde_json::from_str::<Cause>(raw).is_err(),
            "accepted invalid evidence {raw}",
        );
        assert!(
            decode_buffered(raw).is_err(),
            "accepted invalid evidence buffered by a tagged parent: {raw}",
        );
    }
}

fn decode_buffered(raw: &str) -> serde_json::Result<BufferedCapture> {
    serde_json::from_str(&format!(r#"{{"state":"refused","cause":{raw}}}"#))
}

fn cause_tag(cause: &Cause) -> &'static str {
    match cause {
        Cause::EmptyProbes(_) => "empty-probes",
        Cause::UnexpectedProbes(_) => "unexpected-probes",
        Cause::ProbeIndexOrder(_) => "probe-index-order",
        Cause::StepIndexOrder(_) => "step-index-order",
        Cause::SequenceShape(_) => "sequence-shape",
        Cause::AttemptIdentity(_) => "attempt-identity",
        Cause::AttemptOutOfRange(_) => "attempt-out-of-range",
        Cause::TerminalAttemptMismatch(_) => "terminal-attempt-mismatch",
        Cause::CandidateCountMismatch(_) => "candidate-count-mismatch",
        Cause::RepairStatusCandidateMismatch(_) => "repair-status-candidate-mismatch",
        Cause::CandidateOriginIdentityMismatch(_) => "candidate-origin-identity-mismatch",
        Cause::CandidateSelectionMismatch(_) => "candidate-selection-mismatch",
        Cause::CandidateRankOrder(_) => "candidate-rank-order",
        Cause::DuplicateCandidateId(_) => "duplicate-candidate-id",
        Cause::DuplicateAssignmentFingerprint(_) => "duplicate-assignment-fingerprint",
        Cause::RepresentativeCandidateMissing(_) => "representative-candidate-missing",
        Cause::SelectedRepresentativeMismatch(_) => "selected-representative-mismatch",
        Cause::SelectedCandidateNotViable(_) => "selected-candidate-not-viable",
        Cause::OutcomeMismatch(_) => "outcome-mismatch",
        Cause::CommittedProbeMismatch(_) => "committed-probe-mismatch",
        Cause::TerminalAcceptanceMismatch(_) => "terminal-acceptance-mismatch",
        Cause::SelectedProbeOutOfRange(_) => "selected-probe-out-of-range",
        Cause::DecisionMismatch(_) => "decision-mismatch",
    }
}
