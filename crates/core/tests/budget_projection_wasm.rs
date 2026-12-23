// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Browser WASM checks for the shared retained budget wire contract.

#![cfg(target_arch = "wasm32")]

/// Shared budget projection checks exercised in the browser.
#[path = "../../model/tests/support/budget_projection.rs"]
pub mod laws;

wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test::wasm_bindgen_test]
fn canonical_projection_round_trips() {
    laws::round_trips_canonical_budgets();
}

#[wasm_bindgen_test::wasm_bindgen_test]
fn invalid_projection_fails_direct_and_buffered() {
    laws::rejects_contradictions_and_malformed_operands();
}
