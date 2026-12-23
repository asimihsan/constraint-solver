// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic `integer-ucb-log2/v1` fixed-point UCB scoring.
//!
//! All quantities are integers in parts-per-million fixed point (`Q = 10^6`).
//! The scheme follows Hendel's alpha-UCB (Mathematical Programming Computation,
//! 2022) with a base-2 logarithm:
//!
//! - `mean_q = trunc_toward_zero(reward_sum * Q / arm_pulls)`
//! - `root_q = floor_sqrt(floor(max(1, ilog2(total_pulls + 1)) * Q^2 / arm_pulls))`
//! - `exploration_q = floor(coefficient_ppm * root_q / Q)`
//! - `ucb_q = mean_q + exploration_q`
//!
//! Arithmetic uses checked `i64`/`u64` and returns a typed error on overflow.
//! Floats, target-dependent rounding, and silent saturation are forbidden:
//! scores must be bit-identical across native and browser-WASM targets, and a
//! saturated score would silently reorder selection instead of failing.
//! 64-bit intermediates hold every reachable value
//! with wide margin: the largest unsigned intermediate is `63 * Q^2` and the
//! signed product `reward_sum * Q` only overflows past `|reward_sum| ~ 9.2e12`,
//! which is unreachable under realistic iteration budgets.

use std::num::NonZeroU64;

use serde::{Deserialize, Serialize};

use super::error::UcbArithmeticError;

/// Fixed-point scale for UCB scores: one unit is one part per million.
pub const UCB_SCALE_Q: i64 = 1_000_000;

/// Canonical default exploration coefficient: `3.0`, stored as
/// `3_000_000` parts per million.
///
/// Calibrated empirically against the `OperatorRewardTable::robust_default`
/// point scale. Tiered class rewards put arm
/// means a few points apart, so the exploration bonus must also be
/// point-scale to matter: at `0.05` (the pre-calibration default of
/// `50_000` ppm) the bonus is ~0.02 points and selection degenerates to
/// greedy-on-lifetime-mean, which loses to round-robin on heterogeneous
/// corpora. Historical sweeps at 200 and 2,000 iterations found their best
/// range at 2.5 to 3.0, with worse results at 3.5 and above. The Tier-A
/// instances varied by about 0.1 percent across the sweep. Recalibrate
/// the coefficient if the reward table's point scale changes.
pub const DEFAULT_UCB_COEFFICIENT_PPM: u64 = 3_000_000;

/// Canonical default forced-exploration threshold: one pull per arm.
///
/// Cross-solver convention audit (2026-07-15): Choco `UCB1.nextAction` and
/// SCIP/Hendel-2022 `bandit_ucb.c` both force exactly one pull per arm before
/// trusting scores; or-tools CP-SAT's (currently uncalled) `GetUCBScore`
/// forces more than ten. One is the literature default.
pub const DEFAULT_UCB_COLD_START_MIN_PULLS: NonZeroU64 = NonZeroU64::MIN;

/// Stable scoring-scheme label for lifetime (undecayed) UCB statistics.
pub const UCB_SCHEME_LABEL_V1: &str = "integer-ucb-log2/v1";

/// Stable scoring-scheme label for discounted (decay-enabled) UCB statistics.
pub const UCB_SCHEME_LABEL_V2: &str = "integer-ucb-log2/v2";

/// Configuration for the seeded `integer-ucb-log2` selector family.
///
/// With `decay_half_life_decisions = None` (the default) the selector runs
/// the exact `integer-ucb-log2/v1` arithmetic path: scores, replay traces,
/// and serialized state are bit-identical to the pre-decay contract. A
/// finite half-life switches scoring to `integer-ucb-log2/v2` (discounted
/// UCB, implemented by the internal `ucb_discounted` module).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, bon::Builder)]
pub struct UcbConfig {
    /// Non-negative exploration coefficient in parts per million.
    #[builder(default = DEFAULT_UCB_COEFFICIENT_PPM)]
    pub coefficient_ppm: u64,
    /// Minimum pulls per arm before its UCB score is trusted.
    ///
    /// Arms below this threshold are selected first, in seed-derived random
    /// order (Hendel 2022's randomized initialization). Zero is
    /// unrepresentable: scoring a never-pulled arm is a typed arithmetic
    /// error, so at least one forced pull is structurally required. The
    /// threshold compares lifetime retained pulls in both schemes, so cold
    /// start is identical under v1 and v2.
    #[builder(default = DEFAULT_UCB_COLD_START_MIN_PULLS)]
    #[serde(default = "default_cold_start_min_pulls")]
    pub cold_start_min_pulls: NonZeroU64,
    /// Exponential-forgetting half-life in selection decisions.
    ///
    /// `None` (the default) disables decay entirely and preserves bit-exact
    /// `integer-ucb-log2/v1` behavior. `Some(h)` ages every arm's reward sum
    /// **and** pull count by `gamma = 2^(-1/h)` per selection decision
    /// (discounted UCB, Garivier–Moulines): forgetting the count as well as
    /// the mean lets a neglected arm's exploration bonus regrow, which the
    /// EMA-mean/lifetime-count hybrid cannot do. Compare half-lives to
    /// segment lengths: segmented-roulette's 0.9-per-50-iteration decay is
    /// roughly a 329-decision half-life.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decay_half_life_decisions: Option<NonZeroU64>,
    /// Total seeded exploration floor in per-mille (0 disables, max 200).
    ///
    /// With probability `ε` (one seeded draw from the selection RNG stream
    /// per decision, consumed after cold start and before argmax), the
    /// decision selects uniformly among eligible arms. This is a **total**
    /// floor — each of `K` arms receives `ε/K` — not segmented-roulette's
    /// per-arm 20‰ floor, because per-arm floors scale forced exploration
    /// linearly in the portfolio size. With fully discounted counts, stale
    /// arms regain exploration bonus naturally, so the floor is insurance
    /// against lock-in, not the primary adaptation mechanism; a future
    /// change-detection variant would make it load-bearing for detector
    /// observability. The draw's position in the seeded stream is part of
    /// the replay contract: zero consumes no RNG words and keeps the v1
    /// stream bit-exact.
    #[builder(default = 0)]
    #[serde(default, skip_serializing_if = "u64_is_zero")]
    pub epsilon_floor_per_mille: u64,
}

const fn default_cold_start_min_pulls() -> NonZeroU64 {
    DEFAULT_UCB_COLD_START_MIN_PULLS
}

#[cfg_attr(
    target_pointer_width = "64",
    expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde requires a reference predicate; this lint is emitted on 64-bit targets"
    )
)]
const fn u64_is_zero(value: &u64) -> bool {
    *value == 0
}

impl UcbConfig {
    /// Opinionated robust default (`3.0` exploration coefficient, one
    /// forced cold-start pull per arm, decay off, no epsilon floor).
    #[must_use]
    pub const fn robust_default() -> Self {
        Self {
            coefficient_ppm: DEFAULT_UCB_COEFFICIENT_PPM,
            cold_start_min_pulls: DEFAULT_UCB_COLD_START_MIN_PULLS,
            decay_half_life_decisions: None,
            epsilon_floor_per_mille: 0,
        }
    }

    /// Returns the stable scoring-scheme label this configuration selects:
    /// [`UCB_SCHEME_LABEL_V2`] with a finite decay half-life, otherwise
    /// [`UCB_SCHEME_LABEL_V1`]. The epsilon floor changes RNG consumption,
    /// not scoring arithmetic, so it does not affect the scheme label.
    #[must_use]
    pub const fn scheme_label(&self) -> &'static str {
        if self.decay_half_life_decisions.is_some() {
            UCB_SCHEME_LABEL_V2
        } else {
            UCB_SCHEME_LABEL_V1
        }
    }
}

impl Default for UcbConfig {
    fn default() -> Self {
        Self::robust_default()
    }
}

const Q_UNSIGNED: u64 = 1_000_000;
const Q_SQUARED: u64 = 1_000_000_000_000;

/// Retained per-arm bandit state, fed exclusively by ledger-summary deltas.
///
/// Pulls and rewards accrue only through the cumulative-watermark delta path
/// (`OperatorRewardUpdateSource::LedgerSummary`); selection itself never
/// mutates this state, so replay from the same summaries reproduces it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct UcbArmState {
    /// Retained pull count credited from ledger event-count deltas.
    pub pulls: u64,
    /// Saturated cumulative quality-plus-reliability reward.
    pub reward_sum: i64,
}

impl UcbArmState {
    /// Applies one unseen ledger delta: `event_delta` pulls and the saturated
    /// combined reward delta (positive, zero, or negative).
    pub(in crate::lns::operator_selection) const fn apply_delta(
        &mut self,
        event_delta: u64,
        reward_delta: i64,
    ) {
        self.pulls = self.pulls.saturating_add(event_delta);
        self.reward_sum = self.reward_sum.saturating_add(reward_delta);
    }
}

/// Per-arm UCB evidence row embedded in operator-selection records.
///
/// Score terms are retained separately (not just the final score) so
/// controller telemetry can report empirical-mean and exploration components
/// per arm.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct UcbArmEvidence {
    /// Retained pull count at decision time.
    pub pulls: u64,
    /// Saturated cumulative reward at decision time.
    pub reward_sum: i64,
    /// Fixed-point score terms; `None` for zero-pull (cold-start) arms.
    pub score: Option<UcbScore>,
    /// Discounted (`integer-ucb-log2/v2`) effective statistics; present only
    /// when a decay half-life is configured, so v1 evidence payloads stay
    /// byte-identical.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discounted: Option<super::ucb_discounted::DiscountedUcbArmEvidence>,
}

/// Fixed-point UCB score for one arm, with its constituent terms.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct UcbScore {
    /// Truncated-toward-zero empirical mean reward in Q fixed point.
    pub mean_q: i64,
    /// Floor integer square root of the log-over-pulls ratio in Q fixed point.
    pub root_q: u64,
    /// Floor exploration bonus in Q fixed point.
    pub exploration_q: i64,
    /// Final score: `mean_q + exploration_q`.
    pub ucb_q: i64,
}

impl UcbScore {
    /// Computes the full `integer-ucb-log2/v1` score for one arm.
    ///
    /// `reward_sum` is the arm's saturated quality-plus-reliability reward
    /// total, `arm_pulls` its retained pull count (must be non-zero: zero-pull
    /// arms are selected by the cold-start pass, never scored), and
    /// `total_pulls` the checked sum of retained pulls over the arms eligible
    /// in this decision.
    pub fn compute(
        reward_sum: i64,
        arm_pulls: u64,
        total_pulls: u64,
        coefficient_ppm: u64,
    ) -> Result<Self, UcbArithmeticError> {
        let mean_q = Self::mean_q(reward_sum, arm_pulls)?;
        let root_q = Self::exploration_root_q(total_pulls, arm_pulls)?;
        let exploration_q = Self::exploration_q(coefficient_ppm, root_q)?;
        let ucb_q = mean_q
            .checked_add(exploration_q)
            .ok_or(UcbArithmeticError::ScoreOverflow)?;
        Ok(Self {
            mean_q,
            root_q,
            exploration_q,
            ucb_q,
        })
    }

    /// Computes `trunc_toward_zero(reward_sum * Q / arm_pulls)`.
    pub fn mean_q(reward_sum: i64, arm_pulls: u64) -> Result<i64, UcbArithmeticError> {
        if arm_pulls == 0 {
            return Err(UcbArithmeticError::ZeroArmPulls);
        }
        let pulls = i64::try_from(arm_pulls).map_err(|_error| UcbArithmeticError::MeanOverflow)?;
        reward_sum
            .checked_mul(UCB_SCALE_Q)
            .ok_or(UcbArithmeticError::MeanOverflow)?
            .checked_div(pulls)
            .ok_or(UcbArithmeticError::MeanOverflow)
    }

    /// Computes `floor_sqrt(floor(max(1, ilog2(total_pulls + 1)) * Q^2 / arm_pulls))`.
    pub fn exploration_root_q(total_pulls: u64, arm_pulls: u64) -> Result<u64, UcbArithmeticError> {
        if arm_pulls == 0 {
            return Err(UcbArithmeticError::ZeroArmPulls);
        }
        let horizon = total_pulls
            .checked_add(1)
            .ok_or(UcbArithmeticError::TotalPullsOverflow)?;
        let log2 = u64::from(horizon.ilog2()).max(1);
        let ratio = log2
            .checked_mul(Q_SQUARED)
            .ok_or(UcbArithmeticError::ExplorationOverflow)?
            .checked_div(arm_pulls)
            .ok_or(UcbArithmeticError::ExplorationOverflow)?;
        Ok(ratio.isqrt())
    }

    /// Computes `floor(coefficient_ppm * root_q / Q)`.
    pub fn exploration_q(coefficient_ppm: u64, root_q: u64) -> Result<i64, UcbArithmeticError> {
        let scaled = coefficient_ppm
            .checked_mul(root_q)
            .ok_or(UcbArithmeticError::ExplorationOverflow)?
            .checked_div(Q_UNSIGNED)
            .ok_or(UcbArithmeticError::ExplorationOverflow)?;
        i64::try_from(scaled).map_err(|_error| UcbArithmeticError::ExplorationOverflow)
    }
}
