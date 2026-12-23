// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Real-browser WASM canonical LNS search-config identity contract.

#![cfg(target_arch = "wasm32")]

#[path = "support/lns_config_discovery_fixture.rs"]
mod discovery_fixture;
#[path = "support/lns_search_config_parity.rs"]
mod fixture;
#[path = "support/snapshot_parity.rs"]
mod snapshot_parity_support;

use wasm_bindgen_test::wasm_bindgen_test;

wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn browser_matches_native_canonical_lns_search_config() {
    snapshot_parity_support::assert_snapshot_body_matches(
        include_str!("snapshots/lns_search_config__canonical_search_config.snap"),
        &snapshot_parity_support::pretty_json(&fixture::canonical_lns_search_config_json()),
    );
    assert!(!fixture::canonical_lns_search_config_json().is_empty());
    assert!(fixture::common_boundary_is_valid_and_oversized_json_is_rejected());
}

#[wasm_bindgen_test]
fn browser_matches_native_canonical_lns_config_discovery() {
    snapshot_parity_support::assert_snapshot_body_matches(
        include_str!("snapshots/lns_config_discovery__discovery_schema.snap"),
        &snapshot_parity_support::pretty_json(&discovery_fixture::canonical_discovery_schema_json()),
    );
    snapshot_parity_support::assert_snapshot_body_matches(
        include_str!("snapshots/lns_config_discovery__resolved_matrix.snap"),
        &snapshot_parity_support::pretty_json(&discovery_fixture::canonical_resolved_matrix_json()),
    );
    assert!(!discovery_fixture::canonical_discovery_schema_json().is_empty());
    assert!(!discovery_fixture::canonical_resolved_matrix_json().is_empty());
    assert!(discovery_fixture::discovery_matrix_is_internally_consistent());
}
