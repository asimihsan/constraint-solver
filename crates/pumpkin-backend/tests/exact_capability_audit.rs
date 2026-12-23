// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Native audit of the exact finite-domain backend surface.

#[path = "support/exact_capability_facts.rs"]
mod exact_capability_facts;

/// The law: **every exact finite-domain capability has an explicitly asserted
/// disposition, and the tiny exact model solves the same way on both backends.**
#[test]
fn every_exact_capability_has_an_explicit_disposition() {
    exact_capability_facts::assert_capability_dispositions();
    exact_capability_facts::assert_tiny_exact_smoke();
}
