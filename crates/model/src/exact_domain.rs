// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Finite-domain shape helpers shared by the portable model and backends.

pub(super) fn is_contiguous_domain(domain: &[i64]) -> bool {
    let mut values = domain.to_vec();
    values.sort_unstable();
    values.dedup();
    values
        .windows(2)
        .all(|pair| matches!(pair, [left, right] if left.checked_add(1) == Some(*right)))
}
