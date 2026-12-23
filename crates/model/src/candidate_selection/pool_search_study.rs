// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use std::cmp::Ordering;

use super::{AssignmentPoolEntry, BoundedCandidatePool, RetentionState, compare_score_then_key};

impl<T: AssignmentPoolEntry> BoundedCandidatePool<T> {
    /// Compares a score and canonical key to the full canonical pool's worst
    /// retained entry. Diversity pools have no canonical cutoff.
    #[must_use]
    pub fn compare_canonical_cutoff(
        &self,
        score: i128,
        canonical: &[(usize, usize)],
    ) -> Option<Ordering> {
        if self.entries.len() != self.capacity.get()
            || !matches!(self.retention, RetentionState::Canonical)
        {
            return None;
        }
        let cutoff = &self.entries[self.worst_index];
        Some(compare_score_then_key(score, cutoff.pool_score(), || {
            canonical.cmp(cutoff.pool_canonical_key())
        }))
    }
}
