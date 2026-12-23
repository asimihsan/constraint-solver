// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

#![doc = "Browser-WASM exact proposal application context parity contract."]
#![cfg(target_arch = "wasm32")]

#[expect(
    dead_code,
    reason = "shared fixture also owns decision-stream parity contracts"
)]
#[path = "support/lns_decision_stream_fixture.rs"]
mod fixture;
#[expect(
    dead_code,
    reason = "shared fixture support spans native and browser contracts"
)]
#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;
#[path = "support/snapshot_parity.rs"]
mod snapshot_parity_support;

use wasm_bindgen_test::wasm_bindgen_test;

wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn browser_matches_native_application_callback_snapshot() {
    snapshot_parity_support::assert_snapshot_body_matches(
        include_str!("snapshots/lns_decision_stream__application_callbacks.snap"),
        &snapshot_parity_support::pretty_json(&fixture::canonical_application_callback_bytes()),
    );
    assert!(fixture::application_recorder_is_behavior_inert());
}
