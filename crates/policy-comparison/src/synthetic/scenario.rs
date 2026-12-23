// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Scripted per-arm reward processes for the synthetic diagnostics.
//!
//! Rewards are pure integer functions of `(scenario, arm, decision index,
//! per-arm pull index, horizon)` on the same tiered point scale as
//! `OperatorRewardTable::robust_default` (roughly -30..=+120), so the
//! calibrated exploration coefficient stays meaningful. Nothing here draws
//! randomness: the selection seed alone varies runs.

#![expect(
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    reason = "scenario switch points floor-divide the horizon deliberately"
)]
#![expect(
    clippy::match_same_arms,
    reason = "one reward row per (scenario, arm) keeps the script table readable"
)]

/// Scripted non-stationarity scenario over four arms.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SyntheticScenario {
    /// Arm 0 dominates forever (+50 vs +10): bounds the cost of forgetting
    /// a genuinely stationary best arm.
    StationaryDominant,
    /// Arm 1 pays +120 for its first three pulls, then -8 forever; arm 0 is
    /// the steady +50 best: probes lock-in on early lucky arms.
    EarlyLuckyInferior,
    /// Arms 0 and 1 swap +50/-8 roles at the switch decision (half the
    /// horizon): the canonical D-UCB recovery scenario.
    AbruptReversal,
    /// Arm 0 declines linearly from +60 to 0 while arm 1 rises from 0 to
    /// +60, crossing at half the horizon.
    GradualCrossover,
    /// Arm 2 pays +120 on every 25th of its own pulls and -8 otherwise
    /// (negative mean); arm 0 is a steady +20 best: probes jackpot chasing.
    SparseJackpot,
    /// Every arm pays +10: selection should stay near-uniform (maximum
    /// entropy) with no run-away lock-in.
    AllEqual,
}

impl SyntheticScenario {
    /// Canonical scenario order (also the CLI `all` order).
    pub const ALL: [Self; 6] = [
        Self::StationaryDominant,
        Self::EarlyLuckyInferior,
        Self::AbruptReversal,
        Self::GradualCrossover,
        Self::SparseJackpot,
        Self::AllEqual,
    ];

    /// Stable report/CLI label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::StationaryDominant => "stationary-dominant",
            Self::EarlyLuckyInferior => "early-lucky-inferior",
            Self::AbruptReversal => "abrupt-reversal",
            Self::GradualCrossover => "gradual-crossover",
            Self::SparseJackpot => "sparse-jackpot",
            Self::AllEqual => "all-equal",
        }
    }

    /// Resolves a CLI label back to its scenario.
    #[must_use]
    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|scenario| scenario.label() == label)
    }

    /// Decision index at which the best arm changes, when the scenario has
    /// a known switch (used for adaptation-delay measurement).
    #[must_use]
    pub const fn switch_decision(self, decisions: u64) -> Option<u64> {
        match self {
            Self::AbruptReversal | Self::GradualCrossover => Some(decisions / 2),
            Self::StationaryDominant
            | Self::EarlyLuckyInferior
            | Self::SparseJackpot
            | Self::AllEqual => None,
        }
    }

    /// Best arm after the switch (or from the start when no switch exists).
    #[must_use]
    pub const fn post_switch_best_arm(self) -> usize {
        match self {
            Self::AbruptReversal | Self::GradualCrossover => 1,
            Self::StationaryDominant | Self::EarlyLuckyInferior | Self::SparseJackpot => 0,
            Self::AllEqual => 0,
        }
    }

    /// Scripted reward for pulling `arm` at decision `decision` (its
    /// zero-based `arm_pull` overall pull) over a `decisions` horizon.
    #[must_use]
    pub fn reward(self, arm: usize, decision: u64, arm_pull: u64, decisions: u64) -> i64 {
        let horizon = decisions.max(1);
        match (self, arm) {
            (Self::StationaryDominant, 0) => 50,
            (Self::StationaryDominant, _) => 10,
            (Self::EarlyLuckyInferior, 0) => 50,
            (Self::EarlyLuckyInferior, 1) => {
                if arm_pull < 3 {
                    120
                } else {
                    -8
                }
            }
            (Self::EarlyLuckyInferior, _) => 10,
            (Self::AbruptReversal, 0) => {
                if decision < horizon / 2 {
                    50
                } else {
                    -8
                }
            }
            (Self::AbruptReversal, 1) => {
                if decision < horizon / 2 {
                    -8
                } else {
                    50
                }
            }
            (Self::AbruptReversal, _) => 10,
            (Self::GradualCrossover, 0) => {
                linear_share(60, horizon.saturating_sub(decision), horizon)
            }
            (Self::GradualCrossover, 1) => linear_share(60, decision, horizon),
            (Self::GradualCrossover, _) => 10,
            (Self::SparseJackpot, 0) => 20,
            (Self::SparseJackpot, 2) => {
                if arm_pull.checked_rem(25) == Some(0) {
                    120
                } else {
                    -8
                }
            }
            (Self::SparseJackpot, _) => 10,
            (Self::AllEqual, _) => 10,
        }
    }
}

/// `floor(peak * numerator / denominator)` with checked integer arithmetic.
fn linear_share(peak: i64, numerator: u64, denominator: u64) -> i64 {
    let scaled = i128::from(peak)
        .saturating_mul(i128::from(numerator))
        .checked_div(i128::from(denominator.max(1)))
        .unwrap_or(0);
    i64::try_from(scaled).unwrap_or(peak)
}
