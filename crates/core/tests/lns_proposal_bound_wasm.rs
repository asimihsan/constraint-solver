// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Real-browser WASM canonical proposal-bound serialization contract.

#![cfg(target_arch = "wasm32")]

#[path = "support/proposal_bound_parity.rs"]
mod fixture;

use wasm_bindgen_test::wasm_bindgen_test;

wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn browser_wasm_matches_native_canonical_projection_bound_and_errors() {
    assert_eq!(
        String::from_utf8(fixture::canonical_parity_bytes()).expect("JSON is UTF-8"),
        r#"{"projection":{"registered_action_count":1,"actions":[{"action_id":"op:common-max","repair_config_id":"repair-config:default","max_candidates":4294967295}]},"ordinary_bound":{"max_realized_proposals":8589934590,"max_operator_visits":2},"unsupported_error":{"kind":"unsupported-dynamic-repair-pool","action_id":"op:dynamic","selector_id":"dynamic-child"},"overflow_error":{"kind":"arithmetic-overflow","operation":"multiply","left":18446744073709551615,"right":4294967295},"empty_config_authority_error":{"kind":"invalid-action","source":{"kind":"empty-repair-config-id"}},"empty_config_wire_error":{"kind":"empty-repair-config-identity","index":0,"action_id":"op:empty-config"},"oversized_batch_error":{"kind":"candidate-count-exceeds-requested-maximum","requested":2,"returned":3},"oversized_request_error":{"kind":"requested-pool-exceeds-finalized-maximum","requested":3,"finalized_maximum":2}}"#,
    );
}
