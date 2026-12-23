// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Passive operator-selection evidence vocabulary.

use serde::{Deserialize, Serialize};

/// Typed reason an operator action could not produce a neighborhood.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperatorIneligibilityReason {
    /// The child selector returned no neighborhood for the current state.
    SelectorReturnedNoNeighborhood,
    /// A declared pre-choice condition was false.
    PreconditionsUnsatisfied,
    /// A required pre-choice capability was unavailable.
    CapabilityUnavailable,
    /// Pre-choice policy disabled the action.
    Disabled,
}

impl OperatorIneligibilityReason {
    /// Stable trace/log label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::SelectorReturnedNoNeighborhood => "selector-returned-no-neighborhood",
            Self::PreconditionsUnsatisfied => "preconditions-unsatisfied",
            Self::CapabilityUnavailable => "capability-unavailable",
            Self::Disabled => "disabled",
        }
    }
}

/// Selector policy family used for a decision.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperatorSelectionPolicyKind {
    /// Select uniformly at random over eligible actions.
    UniformRandom,
    /// Cycle through eligible actions in registration order.
    RoundRobin,
    /// Probe a bounded operator portfolio from one root state.
    PortfolioSweep,
    /// Select randomly in proportion to static weights.
    StaticWeighted,
    /// Select randomly in proportion to adaptive segmented-roulette weights.
    SegmentedRoulette,
    /// Select by maximum `integer-ucb-log2/v1` score with seeded cold-start
    /// order and seeded tie-breaks.
    Ucb,
    /// Select by discounted Dirichlet Thompson sampling (`dirichlet-ts/v1`):
    /// one posterior sample per arm over the tiered outcome classes, ranked by
    /// sampled expected utility with seeded reservoir tie-breaks.
    DirichletTs,
}

impl OperatorSelectionPolicyKind {
    /// Stable trace/log label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::UniformRandom => "uniform-random",
            Self::RoundRobin => "round-robin",
            Self::PortfolioSweep => "portfolio-sweep",
            Self::StaticWeighted => "static-weighted",
            Self::SegmentedRoulette => "segmented-roulette",
            Self::Ucb => "ucb",
            Self::DirichletTs => "dirichlet-ts",
        }
    }
}
