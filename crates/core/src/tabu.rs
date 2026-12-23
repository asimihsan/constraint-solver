// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Tabu memory keyed by stable domain-neutral search keys.

use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

use crate::{
    EntityId, EvaluatedScore, EvaluationStatus, FeatureKey, MoveKey, StateFingerprint, ViolationKey,
};

/// Key used by tabu memory.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum TabuKey {
    /// Entity-level memory.
    Entity(EntityId),
    /// Move-level memory.
    Move(MoveKey),
    /// Feature-level memory.
    Feature(FeatureKey),
    /// Violation-level memory.
    Violation(ViolationKey),
    /// Whole-state or solution-level memory.
    State(StateFingerprint),
}

/// Shared decision for tabu-key filtering.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TabuDecision {
    /// Keys checked for this candidate.
    pub keys: Vec<TabuKey>,
    /// Keys that are still tabu at the current iteration.
    pub hit_keys: Vec<TabuKey>,
    /// Whether aspiration allows the candidate despite tabu hits.
    pub aspiration: bool,
    /// Whether the candidate should be rejected by tabu memory.
    pub rejected: bool,
}

/// Expiring tabu memory.
///
/// The expiration map may be a hash map despite the repo-wide ordered-iteration
/// determinism contract because its iteration order never escapes: `decision`
/// filters the caller-ordered key list, `expire` uses order-insensitive
/// `retain` and `min`, and reported keys come from the caller's `Vec`s, never
/// from this map. `FxHashMap` is safe here because keys are trusted internal
/// identifiers with no `HashDoS` surface.
#[derive(Clone, Debug, Default)]
pub struct TabuMemory {
    expires_at: FxHashMap<TabuKey, u64>,
    next_expiration: Option<u64>,
}

impl TabuMemory {
    /// Marks a key tabu for `tenure` future iterations after `iteration`.
    pub fn remember(&mut self, key: TabuKey, iteration: u64, tenure: u64) {
        if tenure == 0 {
            return;
        }
        let expires_at = iteration.saturating_add(tenure).saturating_add(1);
        self.set_expiration(key, expires_at);
    }

    /// Marks a key tabu for the first `tenure` iterations, starting at iteration `0`.
    pub fn remember_initial(&mut self, key: TabuKey, tenure: u64) {
        if tenure == 0 {
            return;
        }
        self.set_expiration(key, tenure);
    }

    fn set_expiration(&mut self, key: TabuKey, expires_at: u64) {
        self.expires_at.insert(key, expires_at);
        self.next_expiration = self
            .next_expiration
            .map_or(Some(expires_at), |next_expiration| {
                Some(next_expiration.min(expires_at))
            });
    }

    /// Returns whether `key` is tabu at `iteration`.
    #[must_use]
    pub fn is_tabu(&self, key: &TabuKey, iteration: u64) -> bool {
        self.expires_at
            .get(key)
            .is_some_and(|expires_at| *expires_at > iteration)
    }

    /// Evaluates candidate keys against tabu memory and aspiration.
    #[must_use]
    pub fn decision(
        &self,
        keys: Vec<TabuKey>,
        iteration: u64,
        candidate: &EvaluatedScore,
        best_known: &EvaluatedScore,
    ) -> TabuDecision {
        let hit_keys = keys
            .iter()
            .filter(|key| self.is_tabu(key, iteration))
            .cloned()
            .collect::<Vec<_>>();
        let aspiration = !hit_keys.is_empty() && Self::aspiration_allows(candidate, best_known);
        let rejected = !hit_keys.is_empty() && !aspiration;
        TabuDecision {
            keys,
            hit_keys,
            aspiration,
            rejected,
        }
    }

    /// Returns whether one key rejects the candidate without building evidence.
    #[must_use]
    pub fn rejects(
        &self,
        key: &TabuKey,
        iteration: u64,
        candidate: &EvaluatedScore,
        best_known: &EvaluatedScore,
    ) -> bool {
        self.is_tabu(key, iteration) && !Self::aspiration_allows(candidate, best_known)
    }

    /// Removes expired memory.
    pub fn expire(&mut self, iteration: u64) {
        if self
            .next_expiration
            .is_none_or(|next_expiration| next_expiration > iteration)
        {
            return;
        }
        self.expires_at
            .retain(|_, expires_at| *expires_at > iteration);
        self.next_expiration = self.expires_at.values().copied().min();
    }

    /// Allows tabu override when two model-feasible, schema-comparable scores show improvement.
    ///
    /// Infeasible states and scores from different schemas cannot establish the
    /// model-owned improvement required to override tabu memory.
    #[must_use]
    pub fn aspiration_allows(candidate: &EvaluatedScore, best_known: &EvaluatedScore) -> bool {
        if candidate.status != EvaluationStatus::ModelFeasible
            || best_known.status != EvaluationStatus::ModelFeasible
        {
            return false;
        }
        candidate
            .compare_score(best_known)
            .is_ok_and(std::cmp::Ordering::is_lt)
    }
}

#[cfg(test)]
mod tests {
    use crate::{EvaluatedScore, EvaluationStatus, MultiLevelScore, ScoreSchema};

    use super::TabuMemory;

    fn evaluated(schema_id: &str, value: i64, status: EvaluationStatus) -> EvaluatedScore {
        let schema = ScoreSchema::new(schema_id, 1, ["cost"]).expect("test schema is valid");
        MultiLevelScore::from_values(schema, [value])
            .expect("test score matches schema")
            .evaluated(status)
    }

    #[test]
    fn aspiration_requires_both_states_to_be_model_feasible() {
        let feasible = evaluated("test:tabu", 1, EvaluationStatus::ModelFeasible);
        let infeasible_better = evaluated("test:tabu", 0, EvaluationStatus::ModelInfeasible);
        let infeasible_best = evaluated("test:tabu", 2, EvaluationStatus::ModelInfeasible);

        assert!(!TabuMemory::aspiration_allows(
            &infeasible_better,
            &feasible
        ));
        assert!(!TabuMemory::aspiration_allows(&feasible, &infeasible_best));
    }

    #[test]
    fn aspiration_rejects_scores_with_different_schema_semantics() {
        let candidate = evaluated("test:tabu-candidate", 0, EvaluationStatus::ModelFeasible);
        let best = evaluated("test:tabu-best", 1, EvaluationStatus::ModelFeasible);

        assert!(!TabuMemory::aspiration_allows(&candidate, &best));
    }
}
