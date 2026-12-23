// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Frozen-context pruning records for candidate-option repair.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::CandidateRef;

/// Free candidates removed from a scoped repair model because they conflict
/// with frozen reference choices.
///
/// The keys are candidates that originally belonged to free repair items and
/// were excluded before backend repair. The values are the frozen reference
/// candidates that block each free candidate. A free candidate can have more
/// than one frozen blocker; all blockers are retained for diagnostics and
/// domain validation.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct FrozenConflictPruning {
    blockers_by_pruned_candidate: BTreeMap<CandidateRef, BTreeSet<CandidateRef>>,
}

impl FrozenConflictPruning {
    /// Creates an empty frozen-context pruning record.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            blockers_by_pruned_candidate: BTreeMap::new(),
        }
    }

    /// Records that `pruned_candidate` was removed because it conflicts with
    /// `frozen_blocker`.
    pub(crate) fn insert(&mut self, pruned_candidate: CandidateRef, frozen_blocker: CandidateRef) {
        self.blockers_by_pruned_candidate
            .entry(pruned_candidate)
            .or_default()
            .insert(frozen_blocker);
    }

    /// Returns whether no free candidates were pruned.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.blockers_by_pruned_candidate.is_empty()
    }

    /// Returns the number of distinct free candidates removed.
    #[must_use]
    pub fn pruned_candidate_count(&self) -> usize {
        self.blockers_by_pruned_candidate.len()
    }

    /// Returns the total number of free/frozen conflict pairs recorded.
    #[must_use]
    pub fn conflict_pair_count(&self) -> usize {
        self.blockers_by_pruned_candidate
            .values()
            .map(BTreeSet::len)
            .sum()
    }

    /// Iterates free candidates removed from the scoped repair model.
    pub fn pruned_candidates(&self) -> impl Iterator<Item = &CandidateRef> + '_ {
        self.blockers_by_pruned_candidate.keys()
    }

    /// Iterates frozen reference candidates that block `pruned_candidate`.
    pub fn frozen_blockers_for(
        &self,
        pruned_candidate: &CandidateRef,
    ) -> impl Iterator<Item = &CandidateRef> + '_ {
        self.blockers_by_pruned_candidate
            .get(pruned_candidate)
            .into_iter()
            .flatten()
    }

    /// Returns the number of frozen blockers for `pruned_candidate`.
    #[must_use]
    pub fn frozen_blocker_count_for(&self, pruned_candidate: &CandidateRef) -> usize {
        self.blockers_by_pruned_candidate
            .get(pruned_candidate)
            .map_or(0, BTreeSet::len)
    }

    /// Iterates pruning entries in deterministic candidate-reference order.
    pub fn entries(&self) -> impl Iterator<Item = FrozenConflictPruningEntry<'_>> + '_ {
        self.blockers_by_pruned_candidate
            .iter()
            .map(
                |(pruned_candidate, frozen_blockers)| FrozenConflictPruningEntry {
                    pruned_candidate,
                    frozen_blockers,
                },
            )
    }
}

/// One pruned free candidate and the frozen reference candidates that block it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FrozenConflictPruningEntry<'pruning> {
    pruned_candidate: &'pruning CandidateRef,
    frozen_blockers: &'pruning BTreeSet<CandidateRef>,
}

impl<'pruning> FrozenConflictPruningEntry<'pruning> {
    /// Free candidate removed from the scoped repair model.
    #[must_use]
    pub const fn pruned_candidate(&self) -> &'pruning CandidateRef {
        self.pruned_candidate
    }

    /// Frozen reference candidates that block the free candidate.
    pub fn frozen_blockers(self) -> impl Iterator<Item = &'pruning CandidateRef> + 'pruning {
        self.frozen_blockers.iter()
    }

    /// Number of frozen reference candidates that block the free candidate.
    #[must_use]
    pub fn frozen_blocker_count(&self) -> usize {
        self.frozen_blockers.len()
    }
}
