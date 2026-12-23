// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Early stopping: caller-declared conditions that end a run before its
//! budget does.
//!
//! Three conditions, all pure functions of the iteration history — never the
//! clock, so replay stays prefix-exact and grant boundaries cannot change
//! an ending:
//!
//! - **Feasibility**: the run ends in success
//!   ([`crate::TerminalCause::FeasibilityReached`]) as soon as the best state has no
//!   hard-constraint violations, without inventing a target value for the
//!   problem's domain-specific quality.
//! - **Target score**: the run ends in success
//!   ([`crate::TerminalCause::TargetReached`]) once the best state scores
//!   at or better than the bound, checked from the initial state onward.
//! - **Stagnation**: the run ends
//!   ([`crate::TerminalCause::Stagnated`]) once the count of charged
//!   iterations since the last best-so-far promotion reaches the bound.
//!   Passes count — they are charged; the count runs from the start while
//!   nothing has promoted.
//!
//! With no stopping rule, the engine follows the same iteration sequence.
//! The replay-compatibility test covers this default.

use std::num::NonZeroU64;

use constraint_solver_model::FeasibilityFirstScore;

/// The caller's early-stopping declaration. Absent bounds never fire;
/// [`StoppingRule::none`] is the default on every engine.
#[derive(Clone, Copy, Debug)]
pub struct StoppingRule<Quality> {
    feasible: bool,
    target: Option<FeasibilityFirstScore<Quality>>,
    stagnation: Option<NonZeroU64>,
}

impl<Quality> StoppingRule<Quality> {
    /// No early stopping: the run ends only by budget, exhaustion, or
    /// abandonment.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            feasible: false,
            target: None,
            stagnation: None,
        }
    }

    /// Stops once the best state has no hard-constraint violations.
    ///
    /// Unlike an exact score target, this leaves a quality-bearing problem's
    /// quality unconstrained and therefore does not require a sentinel value.
    #[must_use]
    pub fn with_feasibility_target(mut self) -> Self {
        self.feasible = true;
        self
    }

    /// Adds a target score: the run ends in success once the best state
    /// scores at or better than (`<=`) this bound.
    #[must_use]
    pub fn with_target(mut self, target: FeasibilityFirstScore<Quality>) -> Self {
        self.target = Some(target);
        self
    }

    /// Adds a stagnation bound: the run ends once this many charged
    /// iterations complete without a best-so-far promotion.
    #[must_use]
    pub fn with_stagnation(mut self, bound: NonZeroU64) -> Self {
        self.stagnation = Some(bound);
        self
    }

    /// The target bound, when one is set.
    #[must_use]
    pub const fn target(&self) -> Option<FeasibilityFirstScore<Quality>>
    where
        Quality: Copy,
    {
        self.target
    }

    /// Whether the caller requested termination at first feasibility.
    #[must_use]
    pub const fn feasibility_target(&self) -> bool {
        self.feasible
    }

    /// The stagnation bound, when one is set.
    #[must_use]
    pub const fn stagnation(&self) -> Option<NonZeroU64> {
        self.stagnation
    }
}
