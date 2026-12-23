// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Real-browser WASM objective-attribution evidence parity contract.

#![cfg(target_arch = "wasm32")]

#[path = "support/objective_attribution_parity.rs"]
mod fixture;
#[path = "support/snapshot_parity.rs"]
mod snapshot_parity_support;

use wasm_bindgen_test::wasm_bindgen_test;

wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn browser_objective_attribution_bytes_match_the_native_golden() {
    snapshot_parity_support::assert_snapshot_body_matches(
        include_str!("snapshots/objective_attribution_parity__objective_attribution.snap"),
        &snapshot_parity_support::pretty_json(&fixture::canonical_bytes()),
    );
    assert!(!fixture::canonical_bytes().is_empty());
    assert!(fixture::ownership_cases_are_present());
}
