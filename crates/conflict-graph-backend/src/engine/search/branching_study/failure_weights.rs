// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Monotone per-request weights for conflicts that emptied a branch domain.

use constraint_solver_model::candidate_selection::backend_index::ItemKey;
use serde::Serialize;

/// Work specific to failure-weighted effective-degree branching.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct FailureWeightingWork {
    /// First pair-attributable wipeouts of individual decision trials.
    pub attributed_wipeouts: u64,
    /// Number of distinct unordered item pairs with increased weight.
    pub weighted_pairs: u64,
    /// Largest weight, including the initial weight of one.
    pub maximum_weight: u64,
}

#[derive(Default)]
pub(super) struct FailureWeights {
    // Implicit weight one for every pair before an attributed wipeout. Repeated
    // failures update the same sorted dense pair key in either direction.
    increased: Vec<((u32, u32), u64)>,
    attributed_wipeouts: u64,
}

impl FailureWeights {
    pub(super) fn weight(&self, left: ItemKey, right: ItemKey) -> u64 {
        let pair = unordered_key(left, right);
        self.increased
            .binary_search_by_key(&pair, |&(key, _)| key)
            .map_or(1, |slot| self.increased[slot].1)
    }

    pub(super) fn record(&mut self, source: ItemKey, target: ItemKey) {
        let pair = unordered_key(source, target);
        match self.increased.binary_search_by_key(&pair, |&(key, _)| key) {
            Ok(slot) => {
                let weight = &mut self.increased[slot].1;
                *weight = weight.saturating_add(1);
            }
            Err(slot) => self.increased.insert(slot, (pair, 2)),
        }
        self.attributed_wipeouts = self.attributed_wipeouts.saturating_add(1);
    }

    pub(super) fn work(&self) -> FailureWeightingWork {
        FailureWeightingWork {
            attributed_wipeouts: self.attributed_wipeouts,
            weighted_pairs: u64::try_from(self.increased.len()).unwrap_or(u64::MAX),
            maximum_weight: self
                .increased
                .iter()
                .map(|&(_, weight)| weight)
                .max()
                .unwrap_or(1),
        }
    }
}

fn unordered_key(left: ItemKey, right: ItemKey) -> (u32, u32) {
    let left_ordinal = left.ordinal();
    let right_ordinal = right.ordinal();
    (
        left_ordinal.min(right_ordinal),
        left_ordinal.max(right_ordinal),
    )
}

#[cfg(test)]
mod tests {
    use constraint_solver_model::{
        CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionProblem,
        ValidatedCandidateModel,
    };

    use super::*;

    #[test]
    fn unordered_pair_starts_at_one_and_saturates_in_both_directions() {
        let problem = CandidateSelectionProblem::new("unordered-weight").with_items(
            ["left", "right"].into_iter().map(|name| {
                CandidateSelectionItem::new(name, vec![CandidateSelectionCandidate::new("only")])
            }),
        );
        let model = ValidatedCandidateModel::new(&problem).expect("validated pair");
        let index = model.index();
        let left = index.item_key_by_str("left").expect("left item");
        let right = index.item_key_by_str("right").expect("right item");
        let mut weights = FailureWeights::default();
        assert_eq!(weights.weight(right, left), 1);
        weights.record(left, right);
        assert_eq!(weights.weight(right, left), 2);
        weights.record(right, left);
        assert_eq!(weights.weight(left, right), 3);
        assert_eq!(weights.work().weighted_pairs, 1);
        weights.increased[0].1 = u64::MAX;
        weights.attributed_wipeouts = u64::MAX;
        weights.record(left, right);
        assert_eq!(weights.weight(right, left), u64::MAX);
        assert_eq!(weights.work().attributed_wipeouts, u64::MAX);
    }
}
