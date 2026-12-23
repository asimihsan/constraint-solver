// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Executed browser-WASM half of the shared domain-proof parity contract.

#![cfg(target_arch = "wasm32")]
#![expect(clippy::expect_used, reason = "fixture assertions")]

#[path = "support/domain_proof_parity/mod.rs"]
mod fixture;

use wasm_bindgen_test::wasm_bindgen_test;

wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn browser_executes_shared_real_api_fixture_and_matches_native_bytes() {
    let actual = fixture::canonical_report_bytes();
    let expected = include_bytes!("fixtures/domain_proof_parity.json");
    fixture::assert_component_digests(&actual, expected);
    assert_eq!(actual, expected, "browser and native report bytes differ");
    assert_eq!(
        fixture::sha256_hex(&actual),
        include_str!("fixtures/domain_proof_parity.sha256").trim(),
        "browser report digest differs from native fixture digest"
    );
    wasm_bindgen_test::console_log!(
        "DOMAIN_PROOF_ACTUAL semantic_sha256={} checkpoint_sha256={}",
        fixture::sha256_hex(&actual),
        fixture::checkpoint_sha256_hex()
    );
}

#[wasm_bindgen_test]
fn browser_decodes_and_resumes_native_authenticated_checkpoint() {
    fixture::assert_pinned_checkpoint_resumes();
    assert_eq!(
        fixture::pinned_checkpoint_bytes(),
        include_bytes!("fixtures/domain_proof_checkpoint.json"),
        "compiled checkpoint bytes differ from native fixture"
    );
    assert_eq!(
        fixture::checkpoint_sha256_hex(),
        include_str!("fixtures/domain_proof_checkpoint.sha256").trim(),
        "browser checkpoint digest differs from native fixture digest"
    );
}
