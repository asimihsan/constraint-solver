// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Real-browser WASM production-path proposal-refinement parity contract.

#![cfg(target_arch = "wasm32")]

#[path = "support/operator_refinement_parity.rs"]
mod fixture;
#[expect(dead_code, reason = "shared support exposes broader LNS fixtures")]
#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;
#[path = "support/snapshot_parity.rs"]
mod snapshot_parity_support;

use wasm_bindgen_test::wasm_bindgen_test;

wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn browser_operator_refinement_bytes_match_the_native_golden() {
    snapshot_parity_support::assert_snapshot_body_matches(
        include_str!("snapshots/operator_refinement_parity__operator_refinement.snap"),
        &snapshot_parity_support::pretty_json(&fixture::canonical_bytes()),
    );
    assert!(!fixture::canonical_bytes().is_empty());
    assert!(fixture::production_paths_are_present());
}

#[wasm_bindgen_test]
fn browser_decodes_portable_origin_indices_and_applies_the_runtime_limit() {
    fixture::assert_portable_origins();
}
