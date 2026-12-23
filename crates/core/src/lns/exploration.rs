// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS exploration phase policy.

use serde::{Deserialize, Serialize};

use crate::MultiLevelAcceptanceThresholds;

use super::exploration_report::LnsExplorationPhaseKind;

/// Shared LNS exploration phase policy.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsExplorationConfig {
    /// Initial non-singleton sequence-probe budget.
    ///
    /// Every eligible singleton arm is probed once regardless of this budget.
    /// The budget caps additional sequence probes after singleton coverage.
    pub startup_iterations: u64,
    /// Post-restart non-singleton sequence-probe budget.
    ///
    /// Every eligible singleton arm is probed once regardless of this budget.
    /// The budget caps additional sequence probes after singleton coverage.
    pub restart_iterations: u64,
    /// Maximum operator-sequence depth explored during a sweep.
    ///
    /// Depth `2` is the opinionated default. Higher values remain bounded by
    /// the non-singleton probe budget and use the same sequence-arm machinery.
    #[serde(default = "default_max_sequence_depth")]
    pub max_sequence_depth: u8,
    /// Operator attempts per exploration node, including mandatory coverage.
    ///
    /// The default `2` gives every eligible operator one coverage probe and
    /// one repeated attempt from the same exploration node. Deterministic
    /// operators may produce the same neighborhood; stochastic/capped
    /// operators can use the attempt seed to expose more of their move
    /// distribution without changing steady-state selection.
    #[serde(default = "default_operator_repeat_attempts")]
    pub operator_repeat_attempts: u32,
    /// Per-level score deterioration allowed during exploration, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acceptance_thresholds: Option<MultiLevelAcceptanceThresholds>,
}

const fn default_max_sequence_depth() -> u8 {
    2
}

const fn default_operator_repeat_attempts() -> u32 {
    2
}

impl Default for LnsExplorationConfig {
    fn default() -> Self {
        Self::disabled()
    }
}

impl LnsExplorationConfig {
    /// Creates disabled exploration.
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            startup_iterations: 0,
            restart_iterations: 0,
            max_sequence_depth: default_max_sequence_depth(),
            operator_repeat_attempts: default_operator_repeat_attempts(),
            acceptance_thresholds: None,
        }
    }

    /// Sets the startup exploration window.
    #[must_use]
    pub const fn with_startup_iterations(mut self, startup_iterations: u64) -> Self {
        self.startup_iterations = startup_iterations;
        self
    }

    /// Sets the restart exploration window.
    #[must_use]
    pub const fn with_restart_iterations(mut self, restart_iterations: u64) -> Self {
        self.restart_iterations = restart_iterations;
        self
    }

    /// Sets the maximum sequence depth for exploration sweeps.
    #[must_use]
    pub const fn with_max_sequence_depth(mut self, max_sequence_depth: u8) -> Self {
        self.max_sequence_depth = max_sequence_depth;
        self
    }

    /// Sets operator attempts per exploration node, including the first attempt.
    #[must_use]
    pub const fn with_operator_repeat_attempts(mut self, operator_repeat_attempts: u32) -> Self {
        self.operator_repeat_attempts = operator_repeat_attempts;
        self
    }

    /// Sets the acceptance slack used during exploration windows.
    #[must_use]
    pub fn with_acceptance_thresholds(
        mut self,
        acceptance_thresholds: MultiLevelAcceptanceThresholds,
    ) -> Self {
        self.acceptance_thresholds = Some(acceptance_thresholds);
        self
    }

    pub(super) const fn effective_max_sequence_depth(&self) -> u8 {
        if self.max_sequence_depth == 0 {
            1
        } else {
            self.max_sequence_depth
        }
    }

    pub(super) const fn effective_operator_repeat_attempts(&self) -> u32 {
        if self.operator_repeat_attempts == 0 {
            1
        } else {
            self.operator_repeat_attempts
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct LnsExplorationState {
    config: LnsExplorationConfig,
    restart_probe_budget_pending: u64,
    startup_sweep_consumed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "phase requests are internal data passed between sibling LNS modules"
)]
pub(super) struct LnsExplorationPhaseRequest {
    pub(super) kind: LnsExplorationPhaseKind,
    pub(super) non_singleton_probe_budget: u64,
    pub(super) max_sequence_depth: u8,
    pub(super) operator_repeat_attempts: u32,
    pub(super) acceptance_thresholds: Option<MultiLevelAcceptanceThresholds>,
}

impl LnsExplorationState {
    pub(super) const fn new(config: LnsExplorationConfig) -> Self {
        Self {
            config,
            restart_probe_budget_pending: 0,
            startup_sweep_consumed: false,
        }
    }

    pub(super) fn portfolio_sweep_request(
        &mut self,
        iteration: u64,
    ) -> Option<LnsExplorationPhaseRequest> {
        if iteration == 0 && !self.startup_sweep_consumed && self.config.startup_iterations > 0 {
            self.startup_sweep_consumed = true;
            return Some(LnsExplorationPhaseRequest {
                kind: LnsExplorationPhaseKind::Startup,
                non_singleton_probe_budget: self.config.startup_iterations,
                max_sequence_depth: self.config.effective_max_sequence_depth(),
                operator_repeat_attempts: self.config.effective_operator_repeat_attempts(),
                acceptance_thresholds: self.config.acceptance_thresholds.clone(),
            });
        }
        if self.restart_probe_budget_pending > 0 {
            let budget = self.restart_probe_budget_pending;
            self.restart_probe_budget_pending = 0;
            return Some(LnsExplorationPhaseRequest {
                kind: LnsExplorationPhaseKind::Restart,
                non_singleton_probe_budget: budget,
                max_sequence_depth: self.config.effective_max_sequence_depth(),
                operator_repeat_attempts: self.config.effective_operator_repeat_attempts(),
                acceptance_thresholds: self.config.acceptance_thresholds.clone(),
            });
        }
        None
    }

    pub(super) const fn complete_iteration(&mut self, restored_state: bool) {
        if self.config.restart_iterations == 0 {
            return;
        }
        if restored_state {
            self.restart_probe_budget_pending = self.config.restart_iterations;
        }
    }
}
