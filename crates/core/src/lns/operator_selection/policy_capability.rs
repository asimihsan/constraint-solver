// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Enum-owned operator-selection policy capabilities.

use super::policy::{
    OperatorSelectionDebugMode, OperatorSelectionPolicy, OperatorSelectionPolicyKind,
};

pub(in crate::lns::operator_selection) trait OperatorSelectionPolicyCapability {
    /// Returns whether this configured or effective policy consumes segmented
    /// reward weights.
    ///
    /// Callers that need debug overrides to affect the answer should call this
    /// on `OperatorSelectionPolicy::kind(debug_mode)`, not on the configured
    /// policy directly.
    fn uses_segmented_weight_state(&self) -> bool;

    /// Returns whether this policy retains deterministic UCB arm state.
    fn uses_ucb_arm_state(&self) -> bool;

    /// Returns whether this policy retains per-arm discounted Dirichlet
    /// posterior counts (`dirichlet-ts/v1`).
    fn uses_dirichlet_arm_state(&self) -> bool;

    /// Returns whether one selection decision draws from the seeded
    /// deterministic RNG stream. Every policy RECEIVES the stream (see
    /// [`super::selector::LnsOperatorSelector::choose_slot`]); this gates
    /// which policies actually draw from it and therefore carry RNG
    /// evidence. No policy is RNG-free in the interface sense — non-drawing
    /// policies (round-robin, portfolio sweep) are seeded-deterministic
    /// with zero draws.
    fn uses_selection_rng(&self) -> bool;
}

impl OperatorSelectionPolicyCapability for OperatorSelectionPolicyKind {
    fn uses_segmented_weight_state(&self) -> bool {
        match *self {
            Self::SegmentedRoulette => true,
            Self::UniformRandom
            | Self::RoundRobin
            | Self::PortfolioSweep
            | Self::StaticWeighted
            | Self::Ucb
            | Self::DirichletTs => false,
        }
    }

    fn uses_ucb_arm_state(&self) -> bool {
        match *self {
            Self::Ucb => true,
            Self::UniformRandom
            | Self::RoundRobin
            | Self::PortfolioSweep
            | Self::StaticWeighted
            | Self::SegmentedRoulette
            | Self::DirichletTs => false,
        }
    }

    fn uses_dirichlet_arm_state(&self) -> bool {
        match *self {
            Self::DirichletTs => true,
            Self::UniformRandom
            | Self::RoundRobin
            | Self::PortfolioSweep
            | Self::StaticWeighted
            | Self::SegmentedRoulette
            | Self::Ucb => false,
        }
    }

    fn uses_selection_rng(&self) -> bool {
        match *self {
            Self::UniformRandom
            | Self::StaticWeighted
            | Self::SegmentedRoulette
            | Self::Ucb
            | Self::DirichletTs => true,
            Self::RoundRobin | Self::PortfolioSweep => false,
        }
    }
}

impl OperatorSelectionPolicyCapability for OperatorSelectionPolicy {
    fn uses_segmented_weight_state(&self) -> bool {
        self.kind(OperatorSelectionDebugMode::None)
            .uses_segmented_weight_state()
    }

    fn uses_ucb_arm_state(&self) -> bool {
        self.kind(OperatorSelectionDebugMode::None)
            .uses_ucb_arm_state()
    }

    fn uses_dirichlet_arm_state(&self) -> bool {
        self.kind(OperatorSelectionDebugMode::None)
            .uses_dirichlet_arm_state()
    }

    fn uses_selection_rng(&self) -> bool {
        self.kind(OperatorSelectionDebugMode::None)
            .uses_selection_rng()
    }
}
