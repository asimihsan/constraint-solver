// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};

use super::CandidateSelectionSearchWorkCounter;
use crate::{CandidateSelectionValidationCause, PoolRetentionError};

/// Operand-bearing report projection invariant failures.
#[expect(missing_docs, reason = "variant operands are serialized evidence")]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum CandidateSelectionOutcomeProjectionCause {
    GoalRequest { requested: usize },
    GoalCardinality { retained: usize },
    MoreSolutionsRequest { requested: usize },
    MoreSolutionsCardinality { requested: usize, retained: usize },
    SingleRetainedBeyondOne { retained: usize },
    RetainedBeyondRequest { requested: usize, retained: usize },
    FailedRetained { retained: usize },
}

/// Operand-bearing preparation failure causes retained in backend evidence.
#[expect(missing_docs, reason = "typed operand fields are serialized evidence")]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum CandidateSelectionPreparationCause {
    /// A dense item key was missing from prepared storage.
    MissingItem { item: usize },
    /// A candidate ordinal was outside its local mask.
    CandidateOrdinal { item: usize, ordinal: usize },
    /// Distinct endpoints shared one item key.
    SharedItemKey { left: usize, right: usize },
    /// A singleton mask had no selected bit.
    MissingSingleton { item: usize },
}

/// Search invariant locations retained in backend evidence.
#[expect(missing_docs, reason = "typed operand fields are serialized evidence")]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum CandidateSelectionSearchInvariant {
    /// Missing singleton domain.
    MissingSingleton { item: usize },
    /// Missing candidate in an indexed domain.
    MissingCandidate { item: usize, ordinal: usize },
    /// Missing neighbor mask.
    MissingNeighborMask { item: usize, ordinal: usize },
    /// A propagated domain became empty unexpectedly.
    EmptyDomain { item: usize },
    /// A directed arc index was absent from prepared storage.
    MissingArc { arc: usize },
}

/// Queue observation retained by a failed restoration transition.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum CandidateSelectionRestorationObservation {
    /// No queued item existed where one was required.
    Missing,
    /// A different queued item was observed.
    Item(usize),
}

/// Operand-bearing restoration failure causes retained in backend evidence.
#[expect(missing_docs, reason = "typed operand fields are serialized evidence")]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum CandidateSelectionRestorationCause {
    DomainMarkBeyondTrail {
        mark: usize,
        trail: usize,
    },
    QueueMarkBeyondTrail {
        mark: usize,
        trail: usize,
    },
    LogicalMarkBeyondTrail {
        mark: usize,
        trail: usize,
    },
    EnqueueMismatch {
        expected: usize,
        observed: CandidateSelectionRestorationObservation,
    },
    QueueNotEmpty {
        len: usize,
    },
    PendingDomain {
        item: usize,
    },
    DomainItemMissing {
        item: usize,
        domain_count: usize,
    },
}

/// Operand-bearing search failure causes retained in backend evidence.
#[expect(missing_docs, reason = "typed operand fields are serialized evidence")]
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum CandidateSelectionSearchCause {
    /// A checked search-work counter overflowed.
    CounterOverflow {
        counter: CandidateSelectionSearchWorkCounter,
        current: u64,
        increment: u64,
    },
    /// The search-cycle meter overflowed.
    SearchCycleOverflow { current: u64, increment: u64 },
    /// A closed search invariant failed.
    InvariantViolation {
        invariant: CandidateSelectionSearchInvariant,
    },
    /// Objective scoring failed after a complete assignment.
    ObjectiveEvaluation { term_count: usize },
    /// Portable score validation failed while sealing a retained result.
    ScoreValidation(CandidateSelectionValidationCause),
    /// Search terminal/result cardinalities violated their sealed contract.
    OutcomeProjection(CandidateSelectionOutcomeProjectionCause),
    /// Preparation failed before search began.
    Preparation(CandidateSelectionPreparationCause),
    /// Checked branch restoration failed.
    Restoration(CandidateSelectionRestorationCause),
    /// A lazy retained entry disagreed with the metadata that admitted it.
    PoolRetention(PoolRetentionError),
}
