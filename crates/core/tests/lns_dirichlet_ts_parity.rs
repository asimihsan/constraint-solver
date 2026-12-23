// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Native anchor for the `dirichlet-ts/v1` sampler cross-target parity proof.
//!
//! Snapshots a whitespace-only pretty rendering of the canonical sampler
//! known-answer bytes with insta. The browser-wasm sibling
//! (`lns_dirichlet_ts_wasm.rs`) `include_str!`s the same `.snap` and recomputes
//! the rendering live, so equality across the two is a byte-level proof that
//! the fixed-point sampler is bit-identical on native and wasm32.

#![cfg(not(target_arch = "wasm32"))]

#[path = "support/dirichlet_ts_parity.rs"]
mod fixture;
#[path = "support/snapshot_parity.rs"]
mod snapshot_parity_support;

#[test]
fn native_dirichlet_ts_sampler_kat_is_canonical() {
    let rendered = snapshot_parity_support::pretty_json(&fixture::canonical_sampler_kat_json());
    insta::assert_snapshot!("dirichlet_ts_sampler_kat", rendered);
    assert_ne!(fixture::canonical_sampler_kat_json(), Vec::<u8>::new());
}
