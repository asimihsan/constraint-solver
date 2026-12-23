// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Convenience adapter for tiny clone-oriented problems.
//!
//! This module is deliberately secondary. It exists so small examples can be
//! wrapped while the primary extension point remains reversible mutation.

use crate::{EvaluatedScore, MoveKey, ReversibleProblem};

/// Clone-based candidate accepted by [`CloneAdapter`].
#[derive(Clone, Debug)]
pub struct CloneMove<S> {
    /// Stable move key.
    pub key: MoveKey,
    /// Replacement state.
    pub replacement: S,
}

/// Adapter that turns replacement-state moves into reversible moves.
#[derive(Clone, Debug)]
pub struct CloneAdapter<S, F>
where
    S: Clone,
    F: Fn(&S) -> EvaluatedScore,
{
    fixture_name: String,
    state: S,
    scorer: F,
    moves: Vec<CloneMove<S>>,
}

impl<S, F> CloneAdapter<S, F>
where
    S: Clone,
    F: Fn(&S) -> EvaluatedScore,
{
    /// Creates a clone adapter.
    #[must_use]
    pub fn new(
        fixture_name: impl Into<String>,
        state: S,
        scorer: F,
        moves: Vec<CloneMove<S>>,
    ) -> Self {
        Self {
            fixture_name: fixture_name.into(),
            state,
            scorer,
            moves,
        }
    }
}

impl<S, F> ReversibleProblem for CloneAdapter<S, F>
where
    S: Clone,
    F: Fn(&S) -> EvaluatedScore,
{
    type Move = CloneMove<S>;
    type Undo = S;

    fn fixture_name(&self) -> &str {
        &self.fixture_name
    }

    fn current_score(&self) -> EvaluatedScore {
        (self.scorer)(&self.state)
    }

    fn propose_moves(&self, _iteration: u64, _seed: u64) -> Vec<Self::Move> {
        self.moves.clone()
    }

    fn move_key(&self, candidate: &Self::Move) -> MoveKey {
        candidate.key.clone()
    }

    fn apply(&mut self, candidate: &Self::Move) -> Self::Undo {
        let undo = self.state.clone();
        self.state = candidate.replacement.clone();
        undo
    }

    fn undo(&mut self, undo: Self::Undo) {
        self.state = undo;
    }
}
