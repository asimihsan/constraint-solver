// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Operator-selection policy variants and their configuration payloads.

use std::num::{NonZeroU32, NonZeroU64};

pub use constraint_solver_model::OperatorSelectionPolicyKind;
use serde::{Deserialize, Serialize};

use super::dirichlet_prior_table::DirichletPriorTable;
use super::dirichlet_ts::DirichletTsConfig;
use super::ucb::UcbConfig;

const DEFAULT_SEGMENT_LENGTH: u64 = 50;
const DEFAULT_INITIAL_WEIGHT: u32 = 1_000;
const DEFAULT_MINIMUM_WEIGHT: u32 = 50;
const DEFAULT_DECAY_PER_MILLE: u16 = 900;
const DEFAULT_MINIMUM_PROBABILITY_PER_MILLE: u16 = 20;
const DEFAULT_QUALITY_IMPORTANCE_PER_MILLE: u16 = 700;
const DEFAULT_RELIABILITY_IMPORTANCE_PER_MILLE: u16 = 300;

/// Debug override for reproducible operator-selection ablations.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperatorSelectionDebugMode {
    /// Use the configured policy.
    #[default]
    None,
    /// Force registration-order round robin.
    ForceRoundRobin,
    /// Force static weighted random selection.
    ForceStaticWeighted,
}

/// Public operator-selection policy.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperatorSelectionPolicy {
    /// Select uniformly at random over eligible actions.
    UniformRandom,
    /// Cycle through eligible actions in registration order.
    RoundRobin,
    /// Select randomly in proportion to static weights.
    StaticWeighted,
    /// Select randomly in proportion to segmented adaptive weights.
    SegmentedRoulette {
        /// Segmented-roulette configuration.
        config: SegmentedRouletteConfig,
    },
    /// Select by maximum `integer-ucb-log2/v1` score with seeded cold-start
    /// order and seeded tie-breaks (reproducible per seed).
    Ucb {
        /// Deterministic UCB configuration.
        config: UcbConfig,
    },
    /// Select by discounted Dirichlet Thompson sampling (`dirichlet-ts/v1`),
    /// randomized per seed and non-stationarity-aware via the shared decay
    /// half-life.
    DirichletTs {
        /// Discounted Dirichlet Thompson-sampling configuration.
        config: DirichletTsConfig,
    },
}

impl OperatorSelectionPolicy {
    /// Opinionated adaptive default: seeded deterministic UCB.
    ///
    /// Segmented roulette remains available as the explicit fallback and
    /// ablation baseline via [`Self::SegmentedRoulette`].
    #[must_use]
    pub const fn robust_default() -> Self {
        Self::Ucb {
            config: UcbConfig::robust_default(),
        }
    }

    /// Returns the policy kind encoded by this configuration before any debug override.
    #[must_use]
    pub const fn configured_kind(&self) -> OperatorSelectionPolicyKind {
        match self {
            Self::UniformRandom => OperatorSelectionPolicyKind::UniformRandom,
            Self::RoundRobin => OperatorSelectionPolicyKind::RoundRobin,
            Self::StaticWeighted => OperatorSelectionPolicyKind::StaticWeighted,
            Self::SegmentedRoulette { .. } => OperatorSelectionPolicyKind::SegmentedRoulette,
            Self::Ucb { .. } => OperatorSelectionPolicyKind::Ucb,
            Self::DirichletTs { .. } => OperatorSelectionPolicyKind::DirichletTs,
        }
    }

    /// Returns the effective policy kind after applying a debug override.
    #[must_use]
    pub const fn kind(
        &self,
        debug_mode: OperatorSelectionDebugMode,
    ) -> OperatorSelectionPolicyKind {
        match debug_mode {
            OperatorSelectionDebugMode::ForceRoundRobin => OperatorSelectionPolicyKind::RoundRobin,
            OperatorSelectionDebugMode::ForceStaticWeighted => {
                OperatorSelectionPolicyKind::StaticWeighted
            }
            OperatorSelectionDebugMode::None => self.configured_kind(),
        }
    }

    /// Returns this policy's own configuration payload.
    ///
    /// This is the single variant-to-payload match: adding a policy extends
    /// [`OperatorSelectionPolicyConfig`] once instead of one accessor per
    /// config type, and asking for the "wrong" config type fails at the call
    /// site instead of silently returning an unrelated default.
    #[must_use]
    pub const fn policy_config(&self) -> OperatorSelectionPolicyConfig<'_> {
        match self {
            Self::UniformRandom | Self::RoundRobin | Self::StaticWeighted => {
                OperatorSelectionPolicyConfig::None
            }
            Self::SegmentedRoulette { config } => OperatorSelectionPolicyConfig::Segmented(*config),
            Self::Ucb { config } => OperatorSelectionPolicyConfig::Ucb(*config),
            Self::DirichletTs { config } => OperatorSelectionPolicyConfig::DirichletTs(config),
        }
    }

    /// Returns segmented weight-state parameters, falling back to the robust
    /// default for policies without a segmented payload.
    ///
    /// Slot weight bookkeeping and probability floors run on segmented
    /// machinery regardless of the active policy, so this fallback is
    /// deliberate and explicit in the name.
    #[must_use]
    pub const fn segmented_config_or_default(&self) -> SegmentedRouletteConfig {
        match self.policy_config() {
            OperatorSelectionPolicyConfig::Segmented(config) => config,
            OperatorSelectionPolicyConfig::None
            | OperatorSelectionPolicyConfig::Ucb(_)
            | OperatorSelectionPolicyConfig::DirichletTs(_) => {
                SegmentedRouletteConfig::robust_default()
            }
        }
    }

    /// The per-destroy-family prior table this policy seeds new arms from,
    /// if any.
    ///
    /// Only `dirichlet-ts` models per-class outcome counts, so the other
    /// policies have nowhere to put a prior. `None` for them is the honest
    /// answer rather than a fallback -- unlike
    /// [`Self::segmented_config_or_default`], where the segmented machinery
    /// genuinely does run for every policy.
    #[must_use]
    pub const fn dirichlet_prior_table(&self) -> Option<&DirichletPriorTable> {
        match self.policy_config() {
            OperatorSelectionPolicyConfig::DirichletTs(config) => config.class_priors.as_ref(),
            OperatorSelectionPolicyConfig::None
            | OperatorSelectionPolicyConfig::Segmented(_)
            | OperatorSelectionPolicyConfig::Ucb(_) => None,
        }
    }
}

/// Per-variant configuration payload of an [`OperatorSelectionPolicy`].
///
/// The `dirichlet-ts` payload is **borrowed** while the others are carried by
/// value, which is a performance contract rather than an inconsistency.
/// [`OperatorSelectionPolicy::policy_config`] is called once per selection
/// decision, and `DirichletTsConfig` owns a prior table (a map); returning it
/// by value would clone that map on every decision, against a 2-second
/// deterministic-iteration budget. The other payloads are small `Copy` scalars
/// where a borrow would buy nothing and cost ergonomics.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OperatorSelectionPolicyConfig<'policy> {
    /// The policy carries no configuration payload.
    None,
    /// Segmented-roulette configuration.
    Segmented(SegmentedRouletteConfig),
    /// Deterministic UCB configuration.
    Ucb(UcbConfig),
    /// Discounted Dirichlet Thompson-sampling configuration.
    DirichletTs(&'policy DirichletTsConfig),
}

impl Default for OperatorSelectionPolicy {
    fn default() -> Self {
        Self::robust_default()
    }
}

/// Configuration for the first adaptive segmented-roulette selector.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, bon::Builder)]
pub struct SegmentedRouletteConfig {
    /// Minimum number of LNS iterations per update segment.
    #[builder(default = default_segment_length())]
    pub segment_length: NonZeroU64,
    /// Weight decay in per-mille before adding segment reward.
    #[builder(default = DEFAULT_DECAY_PER_MILLE)]
    pub decay_per_mille: u16,
    /// Starting weight for every action.
    #[builder(default = default_initial_weight())]
    pub initial_weight: NonZeroU32,
    /// Lower bound for adaptive weights.
    #[builder(default = default_minimum_weight())]
    pub minimum_weight: NonZeroU32,
    /// Minimum per-action selection probability in per-mille.
    #[builder(default = DEFAULT_MINIMUM_PROBABILITY_PER_MILLE)]
    pub minimum_probability_per_mille: u16,
    /// Importance of quality rewards in per-mille.
    #[builder(default = DEFAULT_QUALITY_IMPORTANCE_PER_MILLE)]
    pub quality_importance_per_mille: u16,
    /// Importance of reliability rewards in per-mille.
    #[builder(default = DEFAULT_RELIABILITY_IMPORTANCE_PER_MILLE)]
    pub reliability_importance_per_mille: u16,
}

impl SegmentedRouletteConfig {
    /// Opinionated robust defaults for generic LNS.
    #[must_use]
    pub const fn robust_default() -> Self {
        Self {
            segment_length: default_segment_length(),
            decay_per_mille: DEFAULT_DECAY_PER_MILLE,
            initial_weight: default_initial_weight(),
            minimum_weight: default_minimum_weight(),
            minimum_probability_per_mille: DEFAULT_MINIMUM_PROBABILITY_PER_MILLE,
            quality_importance_per_mille: DEFAULT_QUALITY_IMPORTANCE_PER_MILLE,
            reliability_importance_per_mille: DEFAULT_RELIABILITY_IMPORTANCE_PER_MILLE,
        }
    }

    /// Returns the action-count-aware segment length.
    #[must_use]
    pub fn effective_segment_length(self, action_count: usize) -> NonZeroU64 {
        if self.segment_length.get() != DEFAULT_SEGMENT_LENGTH {
            return self.segment_length;
        }
        let action_scaled = u64::try_from(action_count)
            .unwrap_or_else(|_error| u64::MAX.checked_div(5).unwrap_or(u64::MAX))
            .saturating_mul(5);
        non_zero_u64(self.segment_length.get().max(action_scaled.max(1)))
    }

    /// Bounded decay factor.
    #[must_use]
    pub const fn bounded_decay_per_mille(self) -> u16 {
        if self.decay_per_mille > 1_000 {
            1_000
        } else {
            self.decay_per_mille
        }
    }

    /// Bounded quality/reliability importance.
    #[must_use]
    pub const fn bounded_importance(self) -> (u16, u16) {
        (
            if self.quality_importance_per_mille > 1_000 {
                1_000
            } else {
                self.quality_importance_per_mille
            },
            if self.reliability_importance_per_mille > 1_000 {
                1_000
            } else {
                self.reliability_importance_per_mille
            },
        )
    }
}

impl Default for SegmentedRouletteConfig {
    fn default() -> Self {
        Self::robust_default()
    }
}

const fn default_segment_length() -> NonZeroU64 {
    non_zero_u64(DEFAULT_SEGMENT_LENGTH)
}

const fn default_initial_weight() -> NonZeroU32 {
    non_zero_u32(DEFAULT_INITIAL_WEIGHT)
}

const fn default_minimum_weight() -> NonZeroU32 {
    non_zero_u32(DEFAULT_MINIMUM_WEIGHT)
}

const fn non_zero_u32(value: u32) -> NonZeroU32 {
    match NonZeroU32::new(value) {
        Some(non_zero) => non_zero,
        None => NonZeroU32::MIN,
    }
}

const fn non_zero_u64(value: u64) -> NonZeroU64 {
    match NonZeroU64::new(value) {
        Some(non_zero) => non_zero,
        None => NonZeroU64::MIN,
    }
}
