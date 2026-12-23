// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

#![doc = "Browser-WASM canonical LNS decision-stream contract."]
#![cfg(target_arch = "wasm32")]

#[path = "support/exact_single_selector.rs"]
pub mod exact_single_selector;
#[path = "support/exploration_occurrence.rs"]
mod exploration_occurrence;
#[path = "support/lns_decision_stream_fixture.rs"]
mod fixture;
#[expect(
    dead_code,
    reason = "shared support exposes helpers not used by this parity fixture"
)]
#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;
#[path = "support/objective_replay.rs"]
mod objective_replay;
#[path = "support/snapshot_parity.rs"]
mod snapshot_parity_support;

use wasm_bindgen_test::wasm_bindgen_test;

wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn browser_wasm_matches_native_canonical_decision_stream() {
    snapshot_parity_support::assert_snapshot_body_matches(
        include_str!("snapshots/lns_decision_stream__decision_stream.snap"),
        &snapshot_parity_support::pretty_json(&fixture::canonical_decision_stream_bytes()),
    );
}

#[wasm_bindgen_test]
fn browser_wasm_matches_full_searchable_lifecycle_matrix() {
    snapshot_parity_support::assert_snapshot_body_matches(
        include_str!("snapshots/lns_decision_stream__lifecycle_matrix.snap"),
        &snapshot_parity_support::pretty_json(&fixture::canonical_lifecycle_matrix_bytes()),
    );
}

#[wasm_bindgen_test]
fn browser_wasm_matches_native_archive_and_complete_report() {
    snapshot_parity_support::assert_snapshot_body_matches(
        include_str!("snapshots/lns_decision_stream__archive_report.snap"),
        &snapshot_parity_support::pretty_json(&fixture::canonical_archive_report_bytes()),
    );
    snapshot_parity_support::assert_snapshot_body_matches(
        include_str!("snapshots/lns_decision_stream__lns_report.snap"),
        &snapshot_parity_support::pretty_json(&fixture::canonical_lns_report_bytes()),
    );
}

#[wasm_bindgen_test]
fn browser_wasm_decodes_portable_repair_evidence_beyond_pointer_width() {
    let wire = r#"{"RepairAssignmentScoped":{"ignored_count":18446744073709551615}}"#;
    let expected = constraint_solver_model::RepairEvidence::RepairAssignmentScoped {
        ignored_count: u64::MAX,
    };
    let decoded = serde_json::from_str::<constraint_solver_core::RepairEvidence>(wire);
    assert_eq!(
        decoded.ok(),
        Some(expected),
        "a browser must consume the same complete repair evidence at the portable limit"
    );
}

#[wasm_bindgen_test]
fn browser_wasm_matches_exact_application_origins() {
    snapshot_parity_support::assert_snapshot_body_matches(
        include_str!("snapshots/lns_decision_stream__application_callbacks.snap"),
        &snapshot_parity_support::pretty_json(&fixture::canonical_application_callback_bytes()),
    );
    assert!(fixture::application_recorder_is_behavior_inert());
}

#[wasm_bindgen_test]
fn browser_wasm_matches_native_context_mismatch_error_bytes() {
    assert_eq!(
        fixture::context_mismatch_error_bytes(),
        b"ContextIdentityMismatch"
    );
}

#[wasm_bindgen_test]
fn browser_wasm_matches_native_missing_and_duplicate_origin_errors() {
    assert_eq!(
        fixture::missing_origin_error_bytes(),
        b"DanglingPromotionProposal"
    );
    assert_eq!(
        fixture::duplicate_origin_error_bytes(),
        b"DuplicateIdenticalProposal"
    );
}

#[wasm_bindgen_test]
fn objective_trial_refusal_and_selected_replay_preserve_authority() {
    objective_replay::verify();
}

#[wasm_bindgen_test]
fn barren_prefix_reuses_actual_exploration_occurrence() {
    exploration_occurrence::assert_barren_prefix_occurrence();
}

#[wasm_bindgen_test]
fn installed_two_step_returns_terminal_exploration_occurrence() {
    exploration_occurrence::assert_installed_terminal_occurrence();
}
