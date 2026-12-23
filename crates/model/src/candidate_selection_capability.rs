// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, you can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Typed candidate-selection adapter limitation operands.

use serde::{Deserialize, Serialize};

use crate::EntityId;

/// Typed operands for a candidate-selection local-domain-width limitation.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct CandidateSelectionDomainWidth {
    /// Public item whose local domain exceeded the backend limit.
    pub item: EntityId,
    /// Width observed after validation and before backend propagation.
    pub observed_width: usize,
    /// Maximum width accepted by the backend.
    pub maximum_width: usize,
}

impl CandidateSelectionDomainWidth {
    /// Creates a typed local-domain-width diagnostic payload.
    #[must_use]
    pub const fn new(item: EntityId, observed_width: usize, maximum_width: usize) -> Self {
        Self {
            item,
            observed_width,
            maximum_width,
        }
    }
}
