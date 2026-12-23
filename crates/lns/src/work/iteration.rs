// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use std::num::NonZeroU64;

/// The total deterministic work for one run, in whole iterations.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct IterationBudget {
    iterations: NonZeroU64,
}

impl IterationBudget {
    /// Creates a budget of `iterations` charged transactions.
    #[must_use]
    pub const fn iterations(iterations: NonZeroU64) -> Self {
        Self { iterations }
    }

    /// Returns the number of charged iterations.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.iterations.get()
    }
}

/// One driver installment of iteration work.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct IterationGrant {
    iterations: NonZeroU64,
}

impl IterationGrant {
    /// Creates a grant of `iterations` whole transactions.
    #[must_use]
    pub const fn iterations(iterations: NonZeroU64) -> Self {
        Self { iterations }
    }

    /// Returns the number of granted iterations.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.iterations.get()
    }
}
