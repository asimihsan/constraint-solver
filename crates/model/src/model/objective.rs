// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Solver-side objective declarations for normalized models.

use serde::{Deserialize, Serialize};

use crate::{CandidateCostSource, CandidateRef, CandidateTupleCost, EntityId, FeatureKey};

/// Soft objective declaration whose value is a backend-side estimate only.
///
/// Objective terms define portable solver-side estimates. Domains must still
/// apply backend assignments to domain state and recompute their authoritative
/// [`crate::MultiLevelScore`] before accepting repair or LNS candidates.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum ObjectiveDecl {
    /// Minimize weighted absolute distance from a target value.
    MinimizeAbs {
        /// Variable to score.
        variable: EntityId,
        /// Target value.
        target: i64,
        /// Non-negative weight.
        weight: i64,
        /// Stable diagnostic feature key.
        feature: FeatureKey,
        /// Human-readable diagnostic description.
        description: String,
    },
    /// Add a weighted soft cost when a candidate is selected.
    CandidateCost {
        /// Candidate that contributes the cost when selected.
        candidate: CandidateRef,
        /// Stable diagnostic feature key.
        feature: FeatureKey,
        /// Non-negative weight.
        weight: i64,
        /// Raw soft value before weighting. Negative values are allowed.
        value: i64,
        /// Human-readable diagnostic description.
        description: String,
        /// Optional typed source evidence for this cost estimate.
        #[serde(default)]
        sources: Vec<CandidateCostSource>,
    },
    /// Add a weighted soft cost when all listed candidates are selected together.
    CandidateTupleCost {
        /// Candidate tuple participating in the soft interaction.
        candidates: Vec<CandidateRef>,
        /// Stable diagnostic feature key.
        feature: FeatureKey,
        /// Non-negative weight.
        weight: i64,
        /// Raw soft value before weighting. Negative values are allowed.
        value: i64,
        /// Human-readable diagnostic description.
        description: String,
        /// Typed source evidence for this interaction estimate.
        #[serde(default)]
        sources: Vec<CandidateCostSource>,
    },
    /// Explicitly unsupported objective shape that must fail validation.
    Unsupported {
        /// Stable diagnostic feature key for the rejected objective.
        feature: FeatureKey,
        /// Explanation of why the shape is unsupported.
        reason: String,
    },
}

impl ObjectiveDecl {
    /// Creates a weighted absolute-distance objective term.
    #[must_use]
    pub fn minimize_abs(
        variable: impl Into<EntityId>,
        target: i64,
        weight: i64,
        feature: impl Into<FeatureKey>,
        description: impl Into<String>,
    ) -> Self {
        Self::MinimizeAbs {
            variable: variable.into(),
            target,
            weight,
            feature: feature.into(),
            description: description.into(),
        }
    }

    /// Creates a weighted candidate-selection cost term.
    #[must_use]
    pub fn candidate_cost(
        candidate: CandidateRef,
        feature: impl Into<FeatureKey>,
        weight: i64,
        value: i64,
        description: impl Into<String>,
    ) -> Self {
        Self::CandidateCost {
            candidate,
            feature: feature.into(),
            weight,
            value,
            description: description.into(),
            sources: Vec::new(),
        }
    }

    /// Creates a weighted candidate-tuple cost term.
    #[must_use]
    pub fn candidate_tuple_cost(cost: CandidateTupleCost) -> Self {
        Self::CandidateTupleCost {
            candidates: cost.candidates,
            feature: cost.feature,
            weight: cost.weight,
            value: cost.value,
            description: cost.description,
            sources: cost.sources,
        }
    }

    /// Creates an explicitly unsupported objective term.
    #[must_use]
    pub fn unsupported(feature: impl Into<FeatureKey>, reason: impl Into<String>) -> Self {
        Self::Unsupported {
            feature: feature.into(),
            reason: reason.into(),
        }
    }
}
