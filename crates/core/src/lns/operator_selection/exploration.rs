// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Operator-selection exploration policy.

use serde::{Deserialize, Serialize};

/// Bounded exploration layered around an operator selection policy.
///
/// This is intentionally separate from concrete policy configuration: a
/// policy decides how to choose among eligible actions, while this config
/// decides when the operator selector should temporarily ask for deterministic
/// first coverage.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct OperatorSelectionExplorationConfig {
    /// Number of registration-order selection iterations to run when LNS starts.
    pub startup_round_robin_iterations: u64,
    /// Number of registration-order selection iterations to run after an archive restart.
    pub restart_round_robin_iterations: u64,
}

impl OperatorSelectionExplorationConfig {
    /// Creates disabled exploration.
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            startup_round_robin_iterations: 0,
            restart_round_robin_iterations: 0,
        }
    }

    /// Creates startup-only round-robin exploration.
    #[must_use]
    pub const fn startup_round_robin_iterations(startup_round_robin_iterations: u64) -> Self {
        Self {
            startup_round_robin_iterations,
            restart_round_robin_iterations: 0,
        }
    }

    /// Sets restart round-robin exploration iterations.
    #[must_use]
    pub const fn with_restart_round_robin_iterations(
        mut self,
        restart_round_robin_iterations: u64,
    ) -> Self {
        self.restart_round_robin_iterations = restart_round_robin_iterations;
        self
    }
}
