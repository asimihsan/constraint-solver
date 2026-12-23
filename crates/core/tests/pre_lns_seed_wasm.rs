// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Real-browser WASM production-path pre-LNS parity contract.

#![cfg(target_arch = "wasm32")]

#[path = "support/pre_lns_seed_parity.rs"]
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
fn browser_pre_lns_seed_bytes_match_the_native_golden() {
    snapshot_parity_support::assert_snapshot_body_matches(
        include_str!("snapshots/pre_lns_seed_parity__pre_lns_seed.snap"),
        &snapshot_parity_support::pretty_json(&fixture::canonical_bytes()),
    );
    assert!(!fixture::canonical_bytes().is_empty());
    assert!(fixture::production_path_is_present());
}
