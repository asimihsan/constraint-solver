// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{CandidateRef, EntityId, FeatureKey};

/// The typed context in which a candidate reference was required.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize, Error)]
pub enum CandidateSelectionReferenceUse {
    /// A hard conflict endpoint.
    #[error("conflict")]
    Conflict,
    /// A unary objective cost.
    #[error("unary cost")]
    Cost,
    /// A tuple objective cost.
    #[error("tuple cost")]
    TupleCost,
}

/// Operand-bearing causes for candidate-selection model validation.
#[expect(
    missing_docs,
    reason = "variant names and typed operands are serialized evidence"
)]
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize, Error)]
pub enum CandidateSelectionValidationCause {
    /// The stable problem identity was empty.
    #[error("candidate-selection problem identity is empty (byte length {byte_len})")]
    EmptyProblemIdentity { byte_len: usize },
    /// The score schema or score terms were invalid.
    #[error(transparent)]
    ScoreSchema(#[from] crate::ScoreValidationError),
    /// Dense connectivity admission refused a count, buffer layout or join.
    #[error(transparent)]
    DenseComponents(#[from] crate::DenseComponentError),
    /// A dense item index cannot be represented by the backend SPI.
    #[error("item index {index} is outside u32 range")]
    ItemIndexOverflow { index: usize },
    /// A scoped candidate ordinal cannot be represented by the backend SPI.
    #[error("candidate ordinal {ordinal} for item {item} is outside u32 range")]
    CandidateOrdinalOverflow { item: u32, ordinal: usize },
    /// A global candidate index cannot be represented by the backend SPI.
    #[error("candidate index {index} is outside u32 range")]
    CandidateIndexOverflow { index: usize },
    /// An item identifier was repeated.
    #[error("duplicate item {item}")]
    DuplicateItem { item: EntityId },
    /// An item had no selectable candidates.
    #[error("item {item} has no candidates")]
    EmptyCandidates { item: EntityId },
    /// A candidate identifier was repeated within an item.
    #[error("item {item} has duplicate candidate {candidate}")]
    DuplicateCandidate { item: EntityId, candidate: EntityId },
    /// A reference pointed at an unknown candidate.
    #[error("{reference_use} references missing candidate {item}:{candidate}")]
    MissingCandidate {
        reference_use: CandidateSelectionReferenceUse,
        item: EntityId,
        candidate: EntityId,
    },
    /// A tuple objective had fewer than two candidates.
    #[error("tuple cost term {feature} references fewer than two candidates (actual {actual})")]
    TupleArity { feature: FeatureKey, actual: usize },
    /// A tuple objective had no source provenance.
    #[error("tuple cost term {feature} has no source provenance")]
    TupleNoSources { feature: FeatureKey },
    /// A tuple objective repeated a candidate.
    #[error("tuple cost term {feature} references candidate {candidate:?} twice")]
    TupleDuplicateCandidate {
        feature: FeatureKey,
        candidate: CandidateRef,
    },
    /// A tuple objective referenced multiple candidates on one item.
    #[error("tuple cost term {feature} references multiple candidates on the same item {item}")]
    TupleDuplicateItem { feature: FeatureKey, item: EntityId },
    /// A tuple objective duplicated an existing candidate set and feature.
    #[error("duplicate tuple cost term {feature}")]
    DuplicateTupleCost { feature: FeatureKey },
    /// The objective's negative contribution bound overflowed.
    #[error("candidate-selection objective underflows i64 soft score")]
    ObjectiveUnderflow,
    /// The objective's positive contribution bound overflowed.
    #[error("candidate-selection objective overflows i64 soft score")]
    ObjectiveOverflow,
    /// A single objective contribution overflowed.
    #[error("cost term {feature} contribution overflows i64")]
    ContributionOverflow { feature: FeatureKey },
    /// An evaluated selection came from a different model index.
    #[error("candidate-selection evaluated selection belongs to a different index")]
    DenseEvaluationOwnerMismatch,
    /// A dense objective evaluator received generation-mark scratch of the wrong shape.
    #[error("candidate-selection dense membership has length {actual}, expected {expected}")]
    DenseMembershipLength { expected: usize, actual: usize },
    /// Report materialization disagreed with the carried dense objective.
    #[error("candidate-selection dense score is {expected}, report score is {actual}")]
    DenseScoreMismatch { expected: i128, actual: i128 },
}

/// Validation error for a generic candidate-selection problem.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Error)]
#[error("{cause}")]
pub struct CandidateSelectionValidationError {
    cause: CandidateSelectionValidationCause,
}

impl CandidateSelectionValidationError {
    pub(in crate::candidate_selection) const fn from_cause(
        cause: CandidateSelectionValidationCause,
    ) -> Self {
        Self { cause }
    }

    /// Returns the structured validation cause for evidence serialization.
    #[must_use]
    pub const fn validation_cause(&self) -> &CandidateSelectionValidationCause {
        &self.cause
    }
}
