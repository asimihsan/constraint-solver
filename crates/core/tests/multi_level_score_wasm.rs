// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

#![doc = "Browser-WASM canonical multi-level score serialization contract."]
#![cfg(target_arch = "wasm32")]

#[path = "support/multi_level_score_serialization.rs"]
mod fixture;

use wasm_bindgen_test::wasm_bindgen_test;

wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn browser_wasm_matches_native_canonical_score_bytes() {
    assert_eq!(
        fixture::canonical_fixture_bytes(),
        fixture::CANONICAL_FIXTURE_BYTES,
    );
}
