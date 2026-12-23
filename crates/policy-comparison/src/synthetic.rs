// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Synthetic non-stationarity diagnostics for UCB operator selection.
//!
//! Scripted per-arm reward processes drive the real seeded selector with no
//! optimization domain in the loop, so selector dynamics (lock-in,
//! adaptation after a regime change, forced-exploration cost) are isolated
//! from search dynamics. This module is the acceptance harness for
//! discounted UCB (`integer-ucb-log2/v2`): the
//! abrupt-reversal scenario must show a finite half-life recovering where
//! the lifetime-mean v1 policy locks in, and the stationary-dominant
//! scenario bounds the cost of forgetting a genuinely dominant arm.

#[path = "synthetic/metrics.rs"]
mod metrics;
#[path = "synthetic/runner.rs"]
mod runner;
#[path = "synthetic/scenario.rs"]
mod scenario;

use constraint_solver_core::{LnsSearchConfig, OperatorSelectionPolicy, UcbConfig};
use serde::Serialize;

use crate::engine::ComparisonError;

pub use scenario::SyntheticScenario;

/// Schema identifier stamped on emitted synthetic-diagnostics reports.
pub const SYNTHETIC_DIAGNOSTICS_SCHEMA: &str = "constraint-solver-ucb-synthetic-diagnostics/v1";

/// Number of scripted arms in every scenario.
pub const SYNTHETIC_ARM_COUNT: usize = 4;

/// Trailing selection window used for modal-arm adaptation detection.
pub const ADAPTATION_WINDOW: usize = 50;

/// One synthetic-diagnostics run request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SyntheticRunConfig {
    /// Scripted scenario.
    pub scenario: SyntheticScenario,
    /// Number of selection decisions to run.
    pub decisions: u64,
    /// Selection seed (rewards are scripted; the seed drives cold-start
    /// order, tie-breaks, and epsilon-floor draws only).
    pub seed: u64,
    /// UCB configuration under diagnosis.
    pub ucb: UcbConfig,
}

/// Deterministic report for one scenario-config-seed run.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SyntheticScenarioReport {
    /// Equals [`SYNTHETIC_DIAGNOSTICS_SCHEMA`].
    pub report_schema: &'static str,
    /// Scenario label.
    pub scenario: &'static str,
    /// Scoring-scheme label selected by the configuration.
    pub scheme: &'static str,
    /// Selection seed.
    pub seed: u64,
    /// Number of selection decisions.
    pub decisions: u64,
    /// Echoed exploration coefficient in ppm.
    pub coefficient_ppm: u64,
    /// Echoed decay half-life; `None` means decay off (v1).
    pub decay_half_life_decisions: Option<u64>,
    /// Echoed total epsilon floor in per-mille.
    pub epsilon_floor_per_mille: u64,
    /// Sum of scripted rewards of the selected arms (maximize).
    pub cumulative_reward: i64,
    /// Decisions after the scenario switch until the post-switch best arm
    /// becomes the modal selection over the trailing window; `None` for
    /// scenarios without a switch or when adaptation never happens.
    pub adaptation_delay: Option<u64>,
    /// Selection entropy over final pull shares, in milli-bits
    /// (`1000 * log2`; maximum `2000` for four arms).
    pub selection_entropy_milli_bits: u64,
    /// Decisions since each arm was last selected (index-aligned with
    /// [`Self::pull_shares_per_mille`]); `decisions` when never selected.
    pub effective_arm_age: Vec<u64>,
    /// Per-arm pull shares in per-mille of all decisions.
    pub pull_shares_per_mille: Vec<u64>,
}

/// Runs one synthetic scenario under the given UCB configuration.
///
/// The configuration is validated through the real [`LnsSearchConfig`]
/// rules first, so diagnostics can never report on
/// an un-deployable configuration.
pub fn run_synthetic_scenario(
    config: SyntheticRunConfig,
) -> Result<SyntheticScenarioReport, ComparisonError> {
    validate_ucb_config(config.ucb)?;
    runner::run(config)
}

/// Rejects configurations the config layer would reject at deployment time.
fn validate_ucb_config(config: UcbConfig) -> Result<(), ComparisonError> {
    let mut probe = LnsSearchConfig::synthetic(1, 1);
    probe.neighborhood.operator_selection = OperatorSelectionPolicy::Ucb { config };
    match probe.validate() {
        Ok(_validated) => Ok(()),
        Err(source) => Err(ComparisonError::InvalidTuningConfig { source }),
    }
}
