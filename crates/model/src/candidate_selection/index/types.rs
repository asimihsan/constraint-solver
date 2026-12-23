// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::super::{
    CandidateCost, CandidateSelectionValidationCause, CandidateSelectionValidationError,
    CandidateTupleCost,
};

/// Dense backend-SPI key for one candidate-selection item.
///
/// The key is only meaningful with the `CandidateSelectionIndex` that produced
/// it. Public reports and assignments should map it back to `EntityId`.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct ItemKey(u32);

impl ItemKey {
    pub(super) fn new(item_index: usize) -> Result<Self, CandidateSelectionValidationError> {
        let dense_index = u32::try_from(item_index).map_err(|_error| {
            CandidateSelectionValidationError::from_cause(
                CandidateSelectionValidationCause::ItemIndexOverflow { index: item_index },
            )
        })?;
        Ok(Self(dense_index))
    }

    /// Returns this item's deterministic ordinal in the source problem.
    #[must_use]
    pub const fn ordinal(self) -> u32 {
        self.0
    }

    /// Returns this item's dense position for `Vec`-backed SPI storage.
    ///
    /// Item keys are dense ordinals over the source problem, so backends can
    /// store per-item state in a `Vec` indexed by this value.
    #[must_use]
    #[expect(
        clippy::as_conversions,
        reason = "dense u32 handles are indexed on supported 32-bit-or-wider Rust targets"
    )]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// Dense backend-SPI key for one candidate scoped to an indexed item.
///
/// The key is only meaningful with the `CandidateSelectionIndex` that produced
/// it. Public reports and assignments should map it back to `CandidateRef`.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct CandidateKey {
    item: ItemKey,
    ordinal: u32,
    global_ordinal: u32,
}

impl CandidateKey {
    pub(super) fn new(
        item: ItemKey,
        candidate_ordinal: usize,
        global_candidate_ordinal: usize,
    ) -> Result<Self, CandidateSelectionValidationError> {
        let dense_ordinal = u32::try_from(candidate_ordinal).map_err(|_error| {
            CandidateSelectionValidationError::from_cause(
                CandidateSelectionValidationCause::CandidateOrdinalOverflow {
                    item: item.ordinal(),
                    ordinal: candidate_ordinal,
                },
            )
        })?;
        let dense_global_ordinal = u32::try_from(global_candidate_ordinal).map_err(|_error| {
            CandidateSelectionValidationError::from_cause(
                CandidateSelectionValidationCause::CandidateIndexOverflow {
                    index: global_candidate_ordinal,
                },
            )
        })?;
        Ok(Self {
            item,
            ordinal: dense_ordinal,
            global_ordinal: dense_global_ordinal,
        })
    }

    /// Returns the item that owns this candidate.
    #[must_use]
    pub const fn item(self) -> ItemKey {
        self.item
    }

    /// Returns this candidate's deterministic ordinal within its item.
    #[must_use]
    pub const fn ordinal(self) -> u32 {
        self.ordinal
    }

    /// Returns this candidate's deterministic global ordinal in the source
    /// problem.
    #[must_use]
    pub const fn global_ordinal(self) -> u32 {
        self.global_ordinal
    }

    #[expect(
        clippy::as_conversions,
        reason = "dense u32 handles are indexed on supported 32-bit-or-wider Rust targets"
    )]
    /// Returns this candidate's dense position within its item for slot arrays.
    #[must_use]
    pub const fn index(self) -> usize {
        self.ordinal as usize
    }

    /// Returns this candidate's dense global position for `Vec`-backed SPI
    /// storage.
    ///
    /// Global ordinals are dense over all candidates in the source problem,
    /// so backends can store per-candidate state in a `Vec` indexed by this
    /// value.
    #[must_use]
    #[expect(
        clippy::as_conversions,
        reason = "dense u32 handles are indexed on supported 32-bit-or-wider Rust targets"
    )]
    pub const fn global_index(self) -> usize {
        self.global_ordinal as usize
    }
}

/// Backend-SPI hard conflict between two candidate keys.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct IndexedCandidateConflict {
    left: CandidateKey,
    right: CandidateKey,
}

impl IndexedCandidateConflict {
    pub(super) const fn new(left: CandidateKey, right: CandidateKey) -> Self {
        Self { left, right }
    }

    /// Returns the first incompatible candidate.
    #[must_use]
    pub const fn left(self) -> CandidateKey {
        self.left
    }

    /// Returns the second incompatible candidate.
    #[must_use]
    pub const fn right(self) -> CandidateKey {
        self.right
    }
}

/// Backend-SPI soft cost for one candidate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IndexedCandidateCost {
    candidate: CandidateKey,
    cost: CandidateCost,
}

impl IndexedCandidateCost {
    pub(super) const fn new(candidate: CandidateKey, cost: CandidateCost) -> Self {
        Self { candidate, cost }
    }

    /// Returns the indexed candidate that carries this cost.
    #[must_use]
    pub const fn candidate(&self) -> CandidateKey {
        self.candidate
    }

    /// Returns the public cost term backing this indexed cost.
    #[must_use]
    pub const fn cost(&self) -> &CandidateCost {
        &self.cost
    }
}

/// Backend-SPI soft cost for a selected candidate tuple.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IndexedCandidateTupleCost {
    candidates: Vec<CandidateKey>,
    cost: CandidateTupleCost,
}

impl IndexedCandidateTupleCost {
    pub(super) const fn new(candidates: Vec<CandidateKey>, cost: CandidateTupleCost) -> Self {
        Self { candidates, cost }
    }

    /// Returns the indexed candidate tuple participating in the cost.
    #[must_use]
    pub fn candidates(&self) -> &[CandidateKey] {
        &self.candidates
    }

    /// Returns the public tuple-cost term backing this indexed cost.
    #[must_use]
    pub const fn cost(&self) -> &CandidateTupleCost {
        &self.cost
    }
}

/// Size summary for a backend-SPI candidate-selection index.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct CandidateSelectionIndexStats {
    /// Number of indexed items.
    pub item_count: usize,
    /// Number of indexed candidates.
    pub candidate_count: usize,
    /// Number of indexed hard conflicts.
    pub conflict_count: usize,
    /// Number of indexed soft costs.
    pub cost_count: usize,
    /// Number of indexed soft tuple costs.
    pub tuple_cost_count: usize,
}
