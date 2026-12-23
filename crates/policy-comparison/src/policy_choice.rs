// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The set of operator-selection policies under comparison.
//!
//! [`PolicyChoice`] owns the canonical protocol order, the stable string labels,
//! and the mapping to concrete [`OperatorSelectionPolicy`] configurations, so the
//! label set and the run set can never drift apart. `ALL` is the lockstep
//! contract every protocol and report iterates.

use constraint_solver_core::{
    DirichletTsConfig, OperatorSelectionPolicy, SegmentedRouletteConfig, UcbConfig,
};

/// Operator-selection policy under comparison.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PolicyChoice {
    /// Deterministic rotation over eligible operators.
    RoundRobin,
    /// Seeded weighted sampling over static slot weights.
    StaticWeighted,
    /// Adaptive segmented-roulette weighting (the pre-UCB default).
    SegmentedRoulette,
    /// Deterministic integer UCB (`integer-ucb-log2/v1`, the default).
    Ucb,
    /// Discounted Dirichlet Thompson sampling (`dirichlet-ts/v1`).
    DirichletTs,
}

impl PolicyChoice {
    /// Canonical comparison order for the protocol policies.
    pub const ALL: [Self; 5] = [
        Self::RoundRobin,
        Self::StaticWeighted,
        Self::SegmentedRoulette,
        Self::Ucb,
        Self::DirichletTs,
    ];

    /// Stable protocol label for this policy.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::RoundRobin => "round-robin",
            Self::StaticWeighted => "static-weighted",
            Self::SegmentedRoulette => "segmented-roulette",
            Self::Ucb => "ucb",
            Self::DirichletTs => "dirichlet-ts",
        }
    }

    /// Resolves a protocol label back to its policy.
    #[must_use]
    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|policy| policy.label() == label)
    }

    /// Concrete operator-selection policy this comparison choice runs with.
    #[must_use]
    pub const fn policy(self) -> OperatorSelectionPolicy {
        match self {
            Self::RoundRobin => OperatorSelectionPolicy::RoundRobin,
            Self::StaticWeighted => OperatorSelectionPolicy::StaticWeighted,
            Self::SegmentedRoulette => OperatorSelectionPolicy::SegmentedRoulette {
                config: SegmentedRouletteConfig::robust_default(),
            },
            Self::Ucb => OperatorSelectionPolicy::Ucb {
                config: UcbConfig::robust_default(),
            },
            Self::DirichletTs => OperatorSelectionPolicy::DirichletTs {
                config: DirichletTsConfig::robust_default(),
            },
        }
    }
}
