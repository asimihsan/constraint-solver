// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic candidate ranking for the warm solution pool.

use std::cmp::Ordering;

use constraint_solver_model::candidate_selection::backend_index::{
    CandidateKey, DenseObjectiveScore, EvaluatedSelection, ItemKey,
};
use constraint_solver_model::{
    AssignmentPoolEntry, AssignmentPoolMetadata, LazyAssignmentPoolEntry,
};

#[derive(Clone, Debug)]
pub(crate) struct RankedSelection {
    selection: EvaluatedSelection,
    /// Dense item/ordinal key used only while ranking the warm pool.
    stable_key: Vec<(usize, usize)>,
    choices: Vec<(usize, usize)>,
}

impl RankedSelection {
    pub(super) fn new(selection: EvaluatedSelection, stable_key: Vec<(usize, usize)>) -> Self {
        Self {
            choices: selection
                .selected()
                .iter()
                .map(|candidate| (candidate.item().index(), candidate.index()))
                .collect(),
            selection,
            stable_key,
        }
    }

    pub(crate) fn into_parts(self) -> EvaluatedSelection {
        self.selection
    }

    pub(super) fn lazy<'index, 'selection, 'scratch>(
        evaluation: DenseObjectiveScore<'index, 'selection, 'scratch>,
        stable_key: Vec<(usize, usize)>,
        choices: &'scratch [(usize, usize)],
    ) -> LazyRankedSelection<'index, 'selection, 'scratch> {
        LazyRankedSelection {
            evaluation,
            stable_key,
            choices,
        }
    }
}

pub(super) struct LazyRankedSelection<'index, 'selection, 'scratch> {
    evaluation: DenseObjectiveScore<'index, 'selection, 'scratch>,
    stable_key: Vec<(usize, usize)>,
    choices: &'scratch [(usize, usize)],
}

impl LazyAssignmentPoolEntry for LazyRankedSelection<'_, '_, '_> {
    type Entry = RankedSelection;

    fn pool_metadata(&self) -> AssignmentPoolMetadata<'_> {
        AssignmentPoolMetadata::new(self.evaluation.score(), &self.stable_key, self.choices)
    }

    fn materialize(self) -> Self::Entry {
        RankedSelection::new(self.evaluation.snapshot(), self.stable_key)
    }
}

impl AssignmentPoolEntry for RankedSelection {
    fn pool_score(&self) -> i128 {
        self.selection.score()
    }

    fn pool_canonical_key(&self) -> &[(usize, usize)] {
        &self.stable_key
    }

    fn pool_choices(&self) -> &[(usize, usize)] {
        &self.choices
    }
}

impl PartialEq for RankedSelection {
    fn eq(&self, other: &Self) -> bool {
        compare_ranked(self, other) == Ordering::Equal
    }
}

impl Eq for RankedSelection {}

impl PartialOrd for RankedSelection {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for RankedSelection {
    fn cmp(&self, other: &Self) -> Ordering {
        compare_ranked(self, other)
    }
}

pub(super) fn canonical_item_ranks(item_order: &[ItemKey], item_count: usize) -> Vec<usize> {
    let mut ranks = vec![0; item_count];
    for (rank, item) in item_order.iter().enumerate() {
        ranks[item.index()] = rank;
    }
    ranks
}

pub(super) fn canonical_candidate_ranks(
    index: &constraint_solver_model::candidate_selection::backend_index::CandidateSelectionIndex,
    item_order: &[ItemKey],
) -> Vec<usize> {
    let mut ranks = vec![0; index.stats().candidate_count];
    for item in item_order {
        for (rank, candidate) in index
            .canonical_candidate_keys_for_item(*item)
            .iter()
            .enumerate()
        {
            ranks[candidate.global_index()] = rank;
        }
    }
    ranks
}

pub(super) fn stable_assignment_key(
    selected: &[CandidateKey],
    item_ranks: &[usize],
    candidate_ranks: &[usize],
) -> Vec<(usize, usize)> {
    let mut key = selected
        .iter()
        .map(|candidate| {
            (
                item_ranks[candidate.item().index()],
                candidate_ranks[candidate.global_index()],
            )
        })
        .collect::<Vec<_>>();
    key.sort_unstable();
    key
}

pub(super) fn compare_ranked(left: &RankedSelection, right: &RankedSelection) -> Ordering {
    left.selection
        .score()
        .cmp(&right.selection.score())
        .then_with(|| left.stable_key.cmp(&right.stable_key))
}
