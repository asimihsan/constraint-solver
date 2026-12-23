// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Domain-facing reversible optimization traits.

use serde::{Deserialize, Serialize};

use crate::{EvaluatedScore, MoveKey, RegionKey, ViolationKey};

/// Scope touched by an incremental evaluation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum DirtyScope {
    /// A full recompute was used.
    Full,
    /// Specific stable regions were recomputed.
    Regions(Vec<RegionKey>),
}

/// Diagnostic violation reported by a domain evaluator.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ViolationSummary {
    /// Stable violation key.
    pub key: ViolationKey,
    /// Severity suitable for deterministic sorting.
    pub severity: i64,
    /// Human-readable explanation.
    pub message: String,
}

impl ViolationSummary {
    /// Creates a violation summary.
    #[must_use]
    pub fn new(key: impl Into<ViolationKey>, severity: i64, message: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            severity,
            message: message.into(),
        }
    }
}

/// A mutable domain problem that supports reversible candidate moves.
pub trait ReversibleProblem {
    /// Candidate move type.
    type Move: Clone;
    /// Undo payload returned by applying a move.
    type Undo;

    /// Stable fixture name used in machine-checkable proof output.
    fn fixture_name(&self) -> &str;

    /// Returns the current score.
    fn current_score(&self) -> EvaluatedScore;

    /// Proposes candidate moves for the iteration.
    fn propose_moves(&self, iteration: u64, seed: u64) -> Vec<Self::Move>;

    /// Returns a stable key for the move.
    fn move_key(&self, candidate: &Self::Move) -> MoveKey;

    /// Applies a candidate move and returns undo data.
    fn apply(&mut self, candidate: &Self::Move) -> Self::Undo;

    /// Restores state using undo data returned by [`Self::apply`].
    fn undo(&mut self, undo: Self::Undo);

    /// Returns dirty regions touched by the candidate move.
    fn dirty_regions(&self, _candidate: &Self::Move) -> Vec<RegionKey> {
        Vec::new()
    }

    /// Reports top final violations.
    fn top_violations(&self, _limit: usize) -> Vec<ViolationSummary> {
        Vec::new()
    }
}
