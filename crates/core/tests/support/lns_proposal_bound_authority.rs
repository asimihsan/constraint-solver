// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Canonical proposal-bound authority serialization helper.

use super::*;

#[expect(
    unreachable_pub,
    reason = "path-imported test helper is private to its integration test"
)]
pub fn canonical_authority(
    selector: &LnsOperatorSelector<MultiRepairProblem>,
    options: &LnsOptions,
) -> Vec<u8> {
    serde_json::to_vec(&(
        selector
            .proposal_bound_projection()
            .expect("projection")
            .evidence(),
        selector.proposal_realization_bound(options),
    ))
    .expect("canonical JSON")
}
