// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Real-browser WASM proof that the `dirichlet-ts/v1` fixed-point sampler is
//! bit-identical to the native known-answer vectors.
//!
//! The sampler contract is bit-identical native/wasm scores and draws; this
//! recomputes the canonical known-answer bytes in the browser and compares them
//! against the committed native `.snap` body, so a fixed-point kernel that
//! diverged on wasm32 would fail here rather than shipping silently.

#![cfg(target_arch = "wasm32")]

#[path = "support/dirichlet_ts_parity.rs"]
mod fixture;
#[path = "support/snapshot_parity.rs"]
mod snapshot_parity_support;

use wasm_bindgen_test::wasm_bindgen_test;

wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn browser_matches_native_dirichlet_ts_sampler_kat() {
    snapshot_parity_support::assert_snapshot_body_matches(
        include_str!("snapshots/lns_dirichlet_ts_parity__dirichlet_ts_sampler_kat.snap"),
        &snapshot_parity_support::pretty_json(&fixture::canonical_sampler_kat_json()),
    );
    assert!(!fixture::canonical_sampler_kat_json().is_empty());
}
