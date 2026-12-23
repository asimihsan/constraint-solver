// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};

use crate::{
    BackendDiagnosticCause, CandidateRef, CandidateSelectionPoolPolicy,
    CandidateSelectionValidationCause, CandidateTupleCost, CpSolveBudget,
    candidate_selection::OutcomeValidationError,
};

/// Portable operands retained when a platform-sized index cannot form a `u64` rank.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct PortableRankOverflowOperands {
    /// Exact zero-based source index, zero-extended to fixed 128-bit little-endian bytes.
    pub source_index_le_bytes: [u8; 16],
    /// Increment applied to the source index to form the attempted rank.
    pub increment: u8,
    /// Largest representable rank.
    pub maximum_rank: u64,
}

impl PortableRankOverflowOperands {
    /// Preserves every bit of a platform-sized source index in fixed-width limbs.
    #[must_use]
    pub fn from_source_index(source_index: usize, increment: u8, maximum_rank: u64) -> Self {
        // The native-width bytes are normalized before entering serialized evidence.
        #[expect(
            clippy::little_endian_bytes,
            reason = "native source-index bytes are zero-extended to one fixed-width wire shape"
        )]
        let native_bytes = source_index.to_le_bytes();
        let mut source_index_le_bytes = [0_u8; 16];
        source_index_le_bytes[..native_bytes.len()].copy_from_slice(&native_bytes);
        Self {
            source_index_le_bytes,
            increment,
            maximum_rank,
        }
    }
}

/// Typed operands for objective-encoding failures in a candidate backend.
#[expect(missing_docs, reason = "variant operands are serialized evidence")]
#[derive(
    Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize, thiserror::Error,
)]
pub enum CandidateSelectionObjectiveEncodingCause {
    #[error("candidate cost contribution overflow for {feature}")]
    CostContributionOverflow { feature: crate::FeatureKey },
    #[error("candidate cost aggregate overflow for {candidate:?}")]
    CostAggregateOverflow { candidate: CandidateRef },
    #[error("candidate cost range overflow for {item}")]
    CostRangeOverflow { item: crate::EntityId },
    #[error("candidate tuple cost range overflow for {feature}")]
    TupleCostRangeOverflow { feature: crate::FeatureKey },
    #[error("candidate tuple cost table size overflow for {feature}")]
    TupleCostTableSizeOverflow { feature: crate::FeatureKey },
    #[error(
        "candidate tuple cost table for {feature} has {row_count} rows, exceeding limit {limit}"
    )]
    TupleCostTableTooLarge {
        feature: crate::FeatureKey,
        row_count: usize,
        limit: usize,
    },
    #[error("candidate objective bound overflow")]
    ObjectiveBoundOverflow,
}

/// Typed operands for a candidate-selection terminal that cannot begin or
/// complete the requested solve.
#[derive(
    Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize, thiserror::Error,
)]
pub enum CandidateSelectionTerminalCause {
    /// The validated model could not be lowered without losing semantics.
    #[error("invalid candidate-selection model: {cause}")]
    InvalidModel {
        /// Closed validation operands retained for diagnosis.
        cause: CandidateSelectionValidationCause,
        /// Budget requested for the invalid model.
        budget: CpSolveBudget,
    },
    /// A requested budget family is outside the backend contract.
    #[error("unsupported candidate-selection budget: {budget:?}")]
    UnsupportedBudget {
        /// Requested budget that was rejected.
        budget: CpSolveBudget,
    },
    /// A pool-retention policy that this backend cannot apply without changing
    /// its solver enumeration contract.
    #[error("candidate-selection backend does not support pool policy {policy:?}")]
    UnsupportedPoolPolicy {
        /// Requested retention policy.
        policy: CandidateSelectionPoolPolicy,
    },
    /// Tuple costs are outside a backend contract that supports only unary
    /// objectives.
    #[error("candidate-selection backend does not support {count} tuple cost terms")]
    UnsupportedTupleCosts {
        /// Number of tuple terms that could not be encoded.
        count: usize,
    },
    /// A backend translation stage rejected a validated model shape.
    #[error("candidate-selection backend diagnostic: {cause:?}")]
    BackendDiagnostic {
        /// Exact typed backend diagnostic retained at the failure boundary.
        cause: BackendDiagnosticCause,
    },
    /// Objective encoding rejected typed operands before search.
    #[error("candidate-selection objective encoding failed: {cause}")]
    ObjectiveEncoding {
        /// Exact objective-encoding cause.
        cause: CandidateSelectionObjectiveEncodingCause,
    },
    /// A unary contribution is negative for a non-negative-cost backend.
    #[error("negative unary contribution for {candidate:?}: weight {weight}, value {value}")]
    NegativeUnaryContribution {
        /// Candidate carrying the rejected contribution.
        candidate: CandidateRef,
        /// Unary multiplier.
        weight: i64,
        /// Raw unary value.
        value: i64,
    },
    /// A tuple contribution is negative for a non-negative-cost backend.
    #[error("negative tuple contribution for {cost:?}")]
    NegativeTupleContribution {
        /// Complete tuple-cost term, including candidates and provenance.
        cost: CandidateTupleCost,
    },
    /// Objective evaluation failed after selecting candidate keys.
    #[error("candidate-selection objective evaluation failed for {term_count} terms")]
    ObjectiveEvaluation {
        /// Number of objective terms supplied to the evaluator.
        term_count: usize,
    },
    /// No search work was started after a capability rejection.
    #[error("candidate-selection search work did not start")]
    WorkNotStarted,
    /// A backend returned only a single-result view for a requested pool.
    #[error("candidate-selection backend cannot return requested pool of {requested}")]
    PoolUnsupported {
        /// Number of solutions requested by the caller.
        requested: usize,
    },
    /// The sealed terminal payload failed its internal validation contract.
    #[error(
        "candidate-selection internal terminal failure: requested {requested}, retained {retained}, observed {observed}"
    )]
    InternalFailure {
        /// Requested pool cardinality.
        requested: usize,
        /// Retained solution cardinality.
        retained: usize,
        /// Distinct solutions observed before retention.
        observed: usize,
    },
    /// A ranked solution index could not be represented as a portable `u64`.
    #[error("candidate-selection rank operands {operands:?} exceed the portable range")]
    CandidateRankOutOfRange {
        /// Exact platform-sized source index and rank offset, encoded portably.
        operands: PortableRankOverflowOperands,
    },
    /// A pool stage returned a solution it had already been asked to exclude.
    #[error("candidate-selection pool repeated the assignment at retained rank {rank}")]
    RepeatedPoolAssignment {
        /// Rank at which this assignment was first accepted by the pool.
        rank: u64,
    },
    /// A pool witness failed to assign exactly one known candidate to every item.
    #[error("candidate-selection pool expected {expected_items} assigned items, got {choices:?}")]
    IncompletePoolAssignment {
        /// Item count of the admitted model.
        expected_items: u64,
        /// Public item and candidate pairs supplied by the stage.
        choices: Vec<CandidateRef>,
    },
    /// A pool witness selected a pair forbidden by the admitted model.
    #[error("candidate-selection pool witness selected conflicting choices {left:?} and {right:?}")]
    ConflictingPoolAssignment {
        /// First selected endpoint of the forbidden pair.
        left: CandidateRef,
        /// Second selected endpoint of the forbidden pair.
        right: CandidateRef,
    },
    /// A stage paired its result with an incompatible stop.
    #[error("candidate-selection pool stage reported {status:?} with stop {stop:?}")]
    PoolStageStatusMismatch {
        /// Status family from the stage outcome.
        status: crate::StatusFamily,
        /// Actual typed stop from that same stage.
        stop: crate::CandidateSelectionTerminationDisposition,
    },
    /// A backend producer supplied an incoherent terminal draft.
    #[error("candidate-selection outcome construction failed: {cause}")]
    OutcomeConstruction {
        /// Exact invariant rejected by the shared terminal validator.
        cause: OutcomeValidationError,
    },
}
