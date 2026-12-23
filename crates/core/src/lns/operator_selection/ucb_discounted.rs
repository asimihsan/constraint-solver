// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Discounted (`integer-ucb-log2/v2`) arm statistics and scoring.
//!
//! With a finite decay half-life configured, every arm's sufficient
//! statistics — the reward sum **and** the pull count — age by the frozen
//! per-decision factor `gamma = 2^(-1/h)` (see
//! [`super::ucb_decay`]), so a neglected arm's exploration bonus regrows and
//! the arm can be rediscovered after a regime change. This deliberately
//! rejects the "EMA mean + lifetime count" hybrid, which forgets the estimate
//! but keeps stale confidence.
//!
//! Frozen v2 scoring specification (Q = `10^6` score units, Q32 counts):
//!
//! - `mean_q = trunc_toward_zero(reward_sum_q32 * Q / pulls_q32)`
//!   (the Q32 scale factors cancel exactly).
//! - `total_pulls_q32` is the checked sum of **discounted** pull counts over
//!   the arms eligible in this decision; the `ilog2` horizon input is
//!   `floor(total_pulls_q32 / 2^32) + 1` (floor of the fractional discounted
//!   total, plus one, mirroring the v1 `total_pulls + 1` horizon).
//! - `root_q = floor_sqrt(floor(max(1, ilog2(horizon)) * Q^2 * 2^32 /
//!   pulls_q32))` via a `u128` intermediate.
//! - `exploration_q = floor(coefficient_ppm * root_q / Q)`.
//! - Once an arm has any retained pull, its decayed effective count never
//!   truncates below one Q32 unit (`2^-32` pulls, the smallest representable
//!   effective count), so a decayed arm is always scoreable and receives the
//!   maximum representable rejuvenation bonus instead of a typed error.
//!
//! All arithmetic is checked with typed [`UcbArithmeticError`] failures;
//! nothing saturates silently on the scoring path.

#![expect(
    clippy::multiple_inherent_impl,
    reason = "discounted v2 scoring is split from the locked v1 arithmetic in ucb.rs"
)]

use serde::{Deserialize, Serialize};

use super::error::{UcbArithmeticError, UcbArmStateVersionError};
use super::ucb::{UcbArmState, UcbScore};
use super::ucb_decay::{decay_signed_q32, decay_unsigned_q32, pow_q32};

const Q_UNSIGNED_U128: u128 = 1_000_000;
const Q_SQUARED_U128: u128 = 1_000_000_000_000;
const COUNT_SCALE_SHIFT: u32 = 32;

/// Frozen decay parameters for one discounted-arm update or decision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UcbDecayContext {
    /// Materialized per-decision decay factor in Q32 fixed point.
    pub gamma_q32: u64,
    /// Current selection-decision index (the lazy-decay "now").
    pub decision: u64,
}

/// Retained discounted arm statistics for `integer-ucb-log2/v2`.
///
/// Statistics are Q32 fixed point (one pull is `2^32` units) and decay
/// lazily: `last_update_decision` is the watermark the statistics are exact
/// at, and readers age them by `gamma^Δ` with `Δ = now - watermark` before
/// use, so updates fit the cumulative-delta ledger batching without an O(K)
/// pass per feedback. Mutation happens only on credit; selection reads decay
/// on the fly without mutating.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct DiscountedUcbArmState {
    /// Discounted pull count in Q32 fixed point at the watermark.
    pub pulls_q32: u64,
    /// Discounted saturated reward sum in Q32 fixed point at the watermark.
    pub reward_sum_q32: i64,
    /// Selection-decision watermark the statistics are exact at.
    pub last_update_decision: u64,
}

impl DiscountedUcbArmState {
    /// Returns the effective `(pulls_q32, reward_sum_q32)` decayed from the
    /// watermark to `context.decision` without mutating the state.
    ///
    /// A positive pull count is floored at one Q32 unit after decay (the
    /// smallest representable effective count), so pulled arms stay
    /// scoreable forever.
    #[must_use]
    pub fn effective_at(&self, context: UcbDecayContext) -> (u64, i64) {
        let elapsed = context.decision.saturating_sub(self.last_update_decision);
        if elapsed == 0 {
            return (self.pulls_q32, self.reward_sum_q32);
        }
        let factor = pow_q32(context.gamma_q32, elapsed);
        let mut pulls = decay_unsigned_q32(self.pulls_q32, factor);
        if self.pulls_q32 > 0 {
            pulls = pulls.max(1);
        }
        (pulls, decay_signed_q32(self.reward_sum_q32, factor))
    }

    /// Applies one unseen ledger delta at `context.decision`: the statistics
    /// decay from the watermark to the current decision, then the delta is
    /// credited at full weight and the watermark advances.
    ///
    /// Accrual mirrors the v1 lifetime path's saturating semantics; the
    /// scoring path stays checked and typed.
    pub(in crate::lns::operator_selection) fn apply_delta(
        &mut self,
        context: UcbDecayContext,
        event_delta: u64,
        reward_delta: i64,
    ) {
        let (pulls, reward) = self.effective_at(context);
        let scaled_events = event_delta.saturating_mul(super::ucb_decay::ONE_Q32);
        let scaled_reward = reward_delta
            .checked_mul(1_i64 << COUNT_SCALE_SHIFT)
            .unwrap_or(if reward_delta < 0 { i64::MIN } else { i64::MAX });
        self.pulls_q32 = pulls.saturating_add(scaled_events);
        self.reward_sum_q32 = reward.saturating_add(scaled_reward);
        self.last_update_decision = context.decision;
    }
}

impl UcbScore {
    /// Computes the full `integer-ucb-log2/v2` score for one discounted arm.
    ///
    /// `reward_sum_q32` and `pulls_q32` are the arm's effective (decayed)
    /// statistics at the current decision, and `total_pulls_q32` the checked
    /// sum of effective pull counts over the eligible arms. `pulls_q32` must
    /// be nonzero: never-pulled arms are cold-started, never scored.
    pub fn compute_discounted(
        reward_sum_q32: i64,
        pulls_q32: u64,
        total_pulls_q32: u64,
        coefficient_ppm: u64,
    ) -> Result<Self, UcbArithmeticError> {
        if pulls_q32 == 0 {
            return Err(UcbArithmeticError::ZeroArmPulls);
        }
        let mean_q = discounted_mean_q(reward_sum_q32, pulls_q32)?;
        let root_q = discounted_root_q(total_pulls_q32, pulls_q32)?;
        let exploration_q = discounted_exploration_q(coefficient_ppm, root_q)?;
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
}

/// `trunc_toward_zero(reward_sum_q32 * 10^6 / pulls_q32)`; the Q32 scale
/// factors cancel exactly.
fn discounted_mean_q(reward_sum_q32: i64, pulls_q32: u64) -> Result<i64, UcbArithmeticError> {
    let divisor = i128::from(pulls_q32);
    let scaled = i128::from(reward_sum_q32)
        .checked_mul(i128::from(super::ucb::UCB_SCALE_Q))
        .ok_or(UcbArithmeticError::MeanOverflow)?
        .checked_div(divisor)
        .ok_or(UcbArithmeticError::MeanOverflow)?;
    i64::try_from(scaled).map_err(|_error| UcbArithmeticError::MeanOverflow)
}

/// `floor_sqrt(floor(max(1, ilog2(floor(total/2^32) + 1)) * Q^2 * 2^32 / pulls_q32))`.
fn discounted_root_q(total_pulls_q32: u64, pulls_q32: u64) -> Result<u64, UcbArithmeticError> {
    if pulls_q32 == 0 {
        return Err(UcbArithmeticError::ZeroArmPulls);
    }
    let horizon = (total_pulls_q32 >> COUNT_SCALE_SHIFT)
        .checked_add(1)
        .ok_or(UcbArithmeticError::TotalPullsOverflow)?;
    let log2 = u128::from(u64::from(horizon.ilog2()).max(1));
    // log2 <= 63, so log2 * Q^2 * 2^32 < 2^88: no u128 overflow is reachable.
    let ratio = log2
        .checked_mul(Q_SQUARED_U128)
        .and_then(|product| product.checked_mul(u128::from(super::ucb_decay::ONE_Q32)))
        .ok_or(UcbArithmeticError::ExplorationOverflow)?
        .checked_div(u128::from(pulls_q32))
        .ok_or(UcbArithmeticError::ExplorationOverflow)?;
    u64::try_from(ratio.isqrt()).map_err(|_error| UcbArithmeticError::ExplorationOverflow)
}

/// Checked `floor(coefficient_ppm * root_q / 10^6)` over the wider v2 root
/// range (the v1 helper's `u64` product can overflow at v2 magnitudes).
pub(in crate::lns::operator_selection) fn discounted_exploration_q(
    coefficient_ppm: u64,
    root_q: u64,
) -> Result<i64, UcbArithmeticError> {
    let scaled = u128::from(coefficient_ppm)
        .checked_mul(u128::from(root_q))
        .ok_or(UcbArithmeticError::ExplorationOverflow)?
        .checked_div(Q_UNSIGNED_U128)
        .ok_or(UcbArithmeticError::ExplorationOverflow)?;
    i64::try_from(scaled).map_err(|_error| UcbArithmeticError::ExplorationOverflow)
}

/// Evidence row for one discounted arm at decision time.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct DiscountedUcbArmEvidence {
    /// Effective (decayed) pull count in Q32 fixed point.
    pub effective_pulls_q32: u64,
    /// Effective (decayed) reward sum in Q32 fixed point.
    pub effective_reward_sum_q32: i64,
    /// Watermark decision the retained statistics were exact at.
    pub last_update_decision: u64,
}

/// Whether one UCB decision was an epsilon-floor draw, and what was drawn.
///
/// Present in evidence only when `epsilon_floor_per_mille > 0`; the pure-v1
/// configuration serializes no floor evidence, keeping v1 replay payloads
/// byte-identical.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct UcbEpsilonFloorEvidence {
    /// Uniform per-mille word drawn from the seeded selection stream.
    pub drawn_per_mille: u64,
    /// True when the draw fell below the configured floor probability and a
    /// uniform eligible arm was selected instead of the argmax.
    pub floor_selected: bool,
}

/// Versioned serialization envelope for retained UCB arm state.
///
/// The v1 schema carries only lifetime statistics; the v2 schema adds the
/// discounted statistics required by a decay-enabled selector. Hydration is
/// fail-closed in both directions: v1 state cannot silently enter a
/// decay-enabled selector (its discounted statistics would be fabricated),
/// and v2 state cannot silently enter a decay-disabled selector (its
/// discounted evidence would be dropped).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "schema")]
pub enum VersionedUcbArmState {
    /// `ucb-arm-state/v1`: lifetime statistics only.
    #[serde(rename = "ucb-arm-state/v1")]
    V1 {
        /// Lifetime pull count and saturated reward sum.
        lifetime: UcbArmState,
    },
    /// `ucb-arm-state/v2`: lifetime plus discounted statistics.
    #[serde(rename = "ucb-arm-state/v2")]
    V2 {
        /// Lifetime pull count and saturated reward sum.
        lifetime: UcbArmState,
        /// Discounted Q32 statistics with their lazy-decay watermark.
        discounted: DiscountedUcbArmState,
    },
}

impl VersionedUcbArmState {
    /// Hydrates arm state for a selector whose decay configuration is known,
    /// rejecting any schema/configuration mismatch fail-closed.
    pub const fn into_selector_state(
        self,
        decay_enabled: bool,
    ) -> Result<(UcbArmState, Option<DiscountedUcbArmState>), UcbArmStateVersionError> {
        match (self, decay_enabled) {
            (Self::V1 { lifetime }, false) => Ok((lifetime, None)),
            (Self::V1 { .. }, true) => Err(UcbArmStateVersionError::V1IntoDecayEnabled),
            (
                Self::V2 {
                    lifetime,
                    discounted,
                },
                true,
            ) => Ok((lifetime, Some(discounted))),
            (Self::V2 { .. }, false) => Err(UcbArmStateVersionError::V2IntoDecayDisabled),
        }
    }
}
