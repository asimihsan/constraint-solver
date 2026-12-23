// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! WASM smoke for the exact finite-domain backend surface.

#![cfg(target_arch = "wasm32")]

#[path = "support/exact_capability_facts.rs"]
mod exact_capability_facts;

use constraint_solver_core::ConstraintBackend as _;
use constraint_solver_pumpkin_backend::PumpkinBackend;
use exact_capability_facts::{
    ExactAuditCapability, ExactAuditDisposition, exact_backend_matrix, with_wasm_runtime,
};
use wasm_bindgen_test::wasm_bindgen_test;

#[wasm_bindgen_test]
fn pumpkin_exact_capability_audit_runs_under_wasm() {
    let matrix = with_wasm_runtime(exact_backend_matrix(&PumpkinBackend.capabilities()));
    assert!(matrix.facts.iter().any(|fact| {
        fact.capability == ExactAuditCapability::WasmRuntime
            && fact.disposition == ExactAuditDisposition::Supported
    }));
    exact_capability_facts::assert_capability_dispositions();
    exact_capability_facts::assert_tiny_exact_smoke();
}
