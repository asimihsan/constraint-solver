// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! UCB operator-selection validation bounds and policy checks.
//!
//! Split from the shared `rules` module so the range constants and the
//! `integer-ucb-log2` policy validator stay together and the parent file
//! stays under the repo line limit. Bounds are re-exported from `rules`
//! (config discovery reads them to publish the tuning surface).

use super::{LnsConfigRule, violation};
use crate::LnsSearchConfigError;

/// Inclusive upper bound for the UCB exploration coefficient (10.0 in ppm).
pub(in crate::lns::config) const LNS_CONFIG_UCB_COEFFICIENT_PPM_MAX: u64 = 10_000_000;
/// Inclusive upper bound for the forced cold-start pulls per arm.
///
/// Generous ceiling over every observed solver convention (Choco and SCIP
/// force one pull per arm, or-tools more than ten).
pub(in crate::lns::config) const LNS_CONFIG_UCB_COLD_START_MIN_PULLS_MAX: u64 = 10_000;
/// Inclusive upper bound for the discounted-UCB half-life in decisions;
/// generous over any realistic deterministic iteration budget (the tuning
/// grid tops out at `100_000`).
pub(in crate::lns::config) const LNS_CONFIG_UCB_DECAY_HALF_LIFE_DECISIONS_MAX: u64 = 1_000_000_000;
/// Inclusive upper bound for the total epsilon exploration floor (20%);
/// beyond this the selector degrades toward uniform-random and the bandit
/// layer stops paying for itself.
pub(in crate::lns::config) const LNS_CONFIG_UCB_EPSILON_FLOOR_PER_MILLE_MAX: u64 = 200;

/// Validates every `integer-ucb-log2` scalar against its inclusive bound.
pub(super) fn validate_ucb_policy(policy: crate::UcbConfig) -> Result<(), LnsSearchConfigError> {
    if policy.coefficient_ppm > LNS_CONFIG_UCB_COEFFICIENT_PPM_MAX {
        return Err(violation(
            LnsConfigRule::ScalarInclusiveRange,
            LnsSearchConfigError::UcbCoefficientOutOfRange {
                value: policy.coefficient_ppm,
                maximum: LNS_CONFIG_UCB_COEFFICIENT_PPM_MAX,
            },
        ));
    }
    if policy.cold_start_min_pulls.get() > LNS_CONFIG_UCB_COLD_START_MIN_PULLS_MAX {
        return Err(violation(
            LnsConfigRule::ScalarInclusiveRange,
            LnsSearchConfigError::UcbColdStartMinPullsOutOfRange {
                value: policy.cold_start_min_pulls.get(),
                maximum: LNS_CONFIG_UCB_COLD_START_MIN_PULLS_MAX,
            },
        ));
    }
    if let Some(half_life) = policy.decay_half_life_decisions
        && half_life.get() > LNS_CONFIG_UCB_DECAY_HALF_LIFE_DECISIONS_MAX
    {
        return Err(violation(
            LnsConfigRule::ScalarInclusiveRange,
            LnsSearchConfigError::UcbDecayHalfLifeOutOfRange {
                value: half_life.get(),
                maximum: LNS_CONFIG_UCB_DECAY_HALF_LIFE_DECISIONS_MAX,
            },
        ));
    }
    if policy.epsilon_floor_per_mille > LNS_CONFIG_UCB_EPSILON_FLOOR_PER_MILLE_MAX {
        return Err(violation(
            LnsConfigRule::ScalarInclusiveRange,
            LnsSearchConfigError::UcbEpsilonFloorOutOfRange {
                value: policy.epsilon_floor_per_mille,
                maximum: LNS_CONFIG_UCB_EPSILON_FLOOR_PER_MILLE_MAX,
            },
        ));
    }
    Ok(())
}
