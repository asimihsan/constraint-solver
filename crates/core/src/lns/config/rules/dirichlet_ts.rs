// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! `dirichlet-ts/v1` operator-selection validation bounds and policy checks.
//!
//! Mirrors the UCB bounds file: the range constants and the `dirichlet-ts`
//! policy validator live together, and the bounds are re-exported from `rules`
//! so config discovery can publish the tuning surface. Thompson sampling is
//! intrinsically randomized, so the scalar knobs are the shared decay half-life
//! (bounded by the same cap as discounted UCB) and the cold-start floor; the
//! per-class priors are pseudo-counts rather than a scalar. Their checked
//! `DirichletClassPriors` value owns the inclusive cap across every table tier,
//! including checked deserialization. The immediate-feedback
//! reward-source contract is not a config field; it is enforced structurally by
//! the selector constructor.

use super::{LnsConfigRule, violation};
use crate::LnsSearchConfigError;

/// Inclusive upper bound for the forced cold-start pulls per arm.
///
/// Same generous ceiling as UCB (Choco/SCIP force one pull per arm); Thompson
/// sampling is already randomized, so one is the literature default.
pub(in crate::lns::config) const LNS_CONFIG_DIRICHLET_TS_COLD_START_MIN_PULLS_MAX: u64 = 10_000;
/// Inclusive upper bound for the Dirichlet decay half-life in decisions.
///
/// The same cap as discounted UCB: the decay reuses the discounted UCB
/// arithmetic, so the representable-range bound is identical.
pub(in crate::lns::config) const LNS_CONFIG_DIRICHLET_TS_DECAY_HALF_LIFE_DECISIONS_MAX: u64 =
    1_000_000_000;

/// Validates every `dirichlet-ts/v1` scalar against its inclusive bound.
pub(super) fn validate_dirichlet_ts_policy(
    policy: &crate::DirichletTsConfig,
) -> Result<(), LnsSearchConfigError> {
    if policy.cold_start_min_pulls.get() > LNS_CONFIG_DIRICHLET_TS_COLD_START_MIN_PULLS_MAX {
        return Err(violation(
            LnsConfigRule::ScalarInclusiveRange,
            LnsSearchConfigError::DirichletTsColdStartMinPullsOutOfRange {
                value: policy.cold_start_min_pulls.get(),
                maximum: LNS_CONFIG_DIRICHLET_TS_COLD_START_MIN_PULLS_MAX,
            },
        ));
    }
    if let Some(half_life) = policy.decay_half_life_decisions
        && half_life.get() > LNS_CONFIG_DIRICHLET_TS_DECAY_HALF_LIFE_DECISIONS_MAX
    {
        return Err(violation(
            LnsConfigRule::ScalarInclusiveRange,
            LnsSearchConfigError::DirichletTsDecayHalfLifeOutOfRange {
                value: half_life.get(),
                maximum: LNS_CONFIG_DIRICHLET_TS_DECAY_HALF_LIFE_DECISIONS_MAX,
            },
        ));
    }
    Ok(())
}
