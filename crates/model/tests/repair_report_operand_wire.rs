// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Model-only controls for portable repair report operands.

#![cfg(not(target_arch = "wasm32"))]

use std::fmt::Debug;

use constraint_solver_model::{
    BackendEvidence, BackendSlot, BackendTarget, CandidateSelectionPoolStatus, CapabilityFeature,
    CapabilityIssue, CapabilityIssueKind, RepairBackendDispatchReason, RepairMode, RepairModelKind,
    RepairPoolStatus,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

fn check_wire<T: Debug + PartialEq + Serialize + DeserializeOwned>(
    value: &T,
    expected: &Value,
) -> Result<(), String> {
    let encoded = serde_json::to_value(value)
        .map_err(|error| format!("encoding {value:?} failed: {error}"))?;
    if &encoded != expected {
        return Err(format!(
            "{value:?} encoded as {encoded}; expected {expected}"
        ));
    }
    let decoded: T = serde_json::from_value(encoded)
        .map_err(|error| format!("reading {value:?} failed: {error}"))?;
    if &decoded != value {
        return Err(format!("read {decoded:?}; expected {value:?}"));
    }
    Ok(())
}

#[test]
fn repair_intent_and_model_kind_keep_their_wire_spellings() {
    assert_eq!(
        RepairMode::default(),
        RepairMode::Feasibility,
        "default repair intent must retain the feasibility contract"
    );
    for (mode, name) in [
        (RepairMode::Feasibility, "Feasibility"),
        (RepairMode::BoundedImprovement, "BoundedImprovement"),
        (RepairMode::LocalOptimalityProof, "LocalOptimalityProof"),
    ] {
        check_wire(&mode, &json!(name)).expect("repair intent retains its wire spelling");
    }

    let kind = RepairModelKind::CandidateSelection;
    assert_eq!(
        kind.label(),
        "candidate-selection",
        "the model kind retains its diagnostic label"
    );
    check_wire(&kind, &json!("CandidateSelection")).expect("model kind retains its wire spelling");
}

#[test]
fn pool_projection_keeps_the_status_label_and_wire_for_each_backend_result() {
    use CandidateSelectionPoolStatus as Backend;
    use RepairPoolStatus as Repair;

    for (backend, expected, label) in [
        (Backend::Exhausted, Repair::Exhausted, "exhausted"),
        (Backend::Truncated, Repair::Truncated, "truncated"),
        (
            Backend::SingleCandidate,
            Repair::SingleCandidate,
            "single-candidate",
        ),
        (Backend::Unsupported, Repair::Unsupported, "unsupported"),
    ] {
        let status = Repair::from(backend);
        assert_eq!(
            status, expected,
            "the backend {backend:?} retains its repair-pool classification"
        );
        assert_eq!(status.label(), label, "the {status:?} label is stable");
        check_wire(&status, &json!(label)).expect("pool status retains its wire spelling");
    }
}

#[test]
fn dispatch_preserves_portable_backend_slots_and_whole_capability_evidence() {
    use RepairBackendDispatchReason as Reason;

    let backend = BackendSlot::new(u32::MAX);
    check_wire(&Reason::Forced, &json!({"kind": "forced"}))
        .expect("forced dispatch keeps its wire tag");
    check_wire(
        &Reason::PreferredSupported {
            preferred_backend: backend,
        },
        &json!({"kind": "preferred-supported", "preferred_backend": u32::MAX}),
    )
    .expect("supported dispatch keeps the complete portable backend slot");
    let issue = CapabilityIssue::new(
        CapabilityIssueKind::UnsupportedFeature,
        "candidate costs unsupported",
        Some(CapabilityFeature::CandidateCosts),
    )
    .with_evidence(BackendEvidence::CapabilityClaim {
        backend,
        target: BackendTarget::Repair,
    });
    check_wire(
        &Reason::PreferredUnsupported {
            preferred_backend: backend,
            issues: vec![issue],
        },
        &json!({
            "kind": "preferred-unsupported",
            "preferred_backend": u32::MAX,
            "issues": [{
                "kind": "UnsupportedFeature",
                "message": "candidate costs unsupported",
                "feature": "CandidateCosts",
                "adapter_limitation": null,
                "evidence": [{"CapabilityClaim": {"backend": u32::MAX, "target": "Repair"}}],
            }],
        }),
    )
    .expect("unsupported dispatch keeps complete capability issue evidence");
}
