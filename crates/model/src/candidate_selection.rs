// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Backend-neutral candidate-selection problem contracts.
//!
//! A candidate-selection problem chooses exactly one candidate for each item,
//! rejects hard-incompatible candidate pairs, and minimizes the summed soft
//! candidate costs. This layer is intentionally domain-neutral: route, box,
//! port, and layout concepts live in downstream adapters.

mod backend;
#[path = "candidate_selection/index.rs"]
pub mod backend_index;
#[path = "candidate_selection/common_evidence.rs"]
mod common_evidence;
#[path = "candidate_selection/pool.rs"]
mod pool;
#[path = "candidate_selection/reports.rs"]
mod reports;
#[path = "candidate_selection/request.rs"]
mod request;
#[path = "candidate_selection/residual_evidence.rs"]
mod residual_evidence;
#[path = "candidate_selection/solution_retention.rs"]
mod solution_retention;
#[path = "candidate_selection/termination.rs"]
mod termination;
#[path = "candidate_selection/validated_model.rs"]
mod validated_model;
#[path = "candidate_selection/validation.rs"]
mod validation;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{CapabilityFeature, CpSolveStatus, EntityId, FeatureKey, MultiLevelScore, SourceLabel};

#[path = "candidate_selection_support.rs"]
mod support;

pub use backend::{CandidateSelectionBackend, SmallCandidateSelectionBackend};
pub use backend_index::CandidateSelectionProblemShape;
pub use common_evidence::{
    CandidateSelectionAssignmentsDisposition, CandidateSelectionCommonEvidence,
    CandidateSelectionSearchWorkDisposition,
};
#[cfg(feature = "retention-study")]
pub use pool::AssignmentCoverageStudyMechanism;
pub use pool::{
    AssignmentPoolEntry, AssignmentPoolMetadata, BoundedCandidatePool,
    CandidateSelectionPoolPolicy, LazyAssignmentPoolEntry, PoolRetentionError, PoolRetentionStats,
};
pub use reports::{
    CandidateSelectionOutcome, CandidateSelectionPoolPhaseMetrics, CandidateSelectionPoolReport,
    CandidateSelectionPoolStatus, CandidateSelectionPoolWorkMetrics, CandidateSelectionReport,
    CandidateSelectionSolution, DeterministicCandidateSelectionPoolReport, OutcomeValidationError,
};
pub use request::{CandidateSelectionPoolRequest, CandidateSelectionSolveRequest};
pub use residual_evidence::{
    CandidateSelectionResidualEvidence, CandidateSelectionTerminalCauseEvidenceError,
};
pub use solution_retention::{
    CandidateSelectionNonEmptySolutions, CandidateSelectionSolutionRetention,
};
use support::candidate_score;
pub use termination::{
    CandidateSelectionContradiction, CandidateSelectionContradictionAbsence,
    CandidateSelectionContradictionReplayError, CandidateSelectionContradictionRetention,
    CandidateSelectionLogicalTransition, CandidateSelectionRetainedContradiction,
    CandidateSelectionSearchTermination, CandidateSelectionStructuralMismatch,
    CandidateSelectionTerminationDisposition, ExhaustedSearchCycleLimit, RetainedChain,
};
pub use validated_model::ValidatedCandidateModel;
pub use validation::{
    CandidateSelectionReferenceUse, CandidateSelectionValidationCause,
    CandidateSelectionValidationError,
};

/// Solver outcome for a candidate-selection backend.
pub type CandidateSelectionStatus = CpSolveStatus;

/// Stable reference to one candidate on one item.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub struct CandidateRef {
    /// Item containing the candidate.
    pub item: EntityId,
    /// Candidate ID scoped to the item.
    pub candidate: EntityId,
}

impl CandidateRef {
    /// Creates a stable candidate reference.
    #[must_use]
    pub fn new(item: impl Into<EntityId>, candidate: impl Into<EntityId>) -> Self {
        Self {
            item: item.into(),
            candidate: candidate.into(),
        }
    }
}

/// One selectable option for an item.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct CandidateSelectionCandidate {
    /// Candidate ID scoped to its item.
    pub id: EntityId,
}

impl CandidateSelectionCandidate {
    /// Creates a selectable candidate.
    #[must_use]
    pub fn new(id: impl Into<EntityId>) -> Self {
        Self { id: id.into() }
    }
}

/// One item that must choose exactly one candidate.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct CandidateSelectionItem {
    /// Stable item ID.
    pub id: EntityId,
    /// Candidates in deterministic order.
    pub candidates: Vec<CandidateSelectionCandidate>,
}

impl CandidateSelectionItem {
    /// Creates an item with selectable candidates.
    #[must_use]
    pub fn new(id: impl Into<EntityId>, candidates: Vec<CandidateSelectionCandidate>) -> Self {
        Self {
            id: id.into(),
            candidates,
        }
    }
}

/// Hard incompatibility between two candidate references.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct CandidateConflict {
    /// First incompatible candidate.
    pub left: CandidateRef,
    /// Second incompatible candidate.
    pub right: CandidateRef,
}

impl CandidateConflict {
    /// Creates a hard incompatibility between two candidates.
    #[must_use]
    pub const fn new(left: CandidateRef, right: CandidateRef) -> Self {
        Self { left, right }
    }
}

/// Soft cost contributed when a candidate is selected.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct CandidateCost {
    /// Candidate that contributes this cost when selected.
    pub candidate: CandidateRef,
    /// Stable diagnostic feature.
    pub feature: FeatureKey,
    /// Multiplier for the raw candidate cost value. Backend support checks the
    /// checked effective contribution `weight * value`; the raw value may be
    /// negative.
    pub weight: i64,
    /// Raw cost value before weighting. This may be negative.
    pub value: i64,
    /// Human-readable diagnostic text.
    pub description: String,
    /// Optional typed source evidence for this cost estimate.
    #[serde(default)]
    pub sources: Vec<CandidateCostSource>,
}

impl CandidateCost {
    /// Creates a soft cost for a candidate.
    #[must_use]
    pub fn new(
        candidate: CandidateRef,
        feature: impl Into<FeatureKey>,
        weight: i64,
        value: i64,
        description: impl Into<String>,
    ) -> Self {
        Self {
            candidate,
            feature: feature.into(),
            weight,
            value,
            description: description.into(),
            sources: Vec::new(),
        }
    }

    /// Attaches typed source evidence to this cost estimate.
    #[must_use]
    pub fn with_sources(mut self, sources: impl IntoIterator<Item = CandidateCostSource>) -> Self {
        self.sources = sources.into_iter().collect();
        self.sources.sort();
        self.sources.dedup();
        self
    }

    /// Returns the exact weighted contribution used for capability admission.
    #[must_use]
    pub fn contribution(&self) -> i128 {
        i128::from(self.weight) * i128::from(self.value)
    }
}

/// Source evidence for a candidate-selection surrogate cost.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct CandidateCostSource {
    /// Stable source label for the generator or measurement that created the cost.
    pub label: SourceLabel,
}

impl CandidateCostSource {
    /// Creates source evidence identified by a readable producer label.
    #[must_use]
    pub fn new(label: impl Into<SourceLabel>) -> Self {
        Self {
            label: label.into(),
        }
    }
}

/// Soft cost contributed when all referenced candidates are selected together.
///
/// This is a sparse k-ary solver-side surrogate preference. It is not a hard
/// compatibility rule and it does not replace domain-owned apply, repair, and
/// authoritative rescoring.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize, bon::Builder)]
#[builder(on(String, into))]
pub struct CandidateTupleCost {
    /// Candidate tuple participating in the soft interaction.
    #[builder(with = |candidates: impl IntoIterator<Item = CandidateRef>| candidates.into_iter().collect())]
    pub candidates: Vec<CandidateRef>,
    /// Stable diagnostic feature.
    #[builder(with = |feature: impl Into<FeatureKey>| feature.into())]
    pub feature: FeatureKey,
    /// Multiplier for the raw interaction value. Backend support checks the
    /// checked effective contribution `weight * value`; the raw value may be
    /// negative.
    pub weight: i64,
    /// Raw interaction value before weighting. This may be negative.
    pub value: i64,
    /// Human-readable diagnostic text.
    pub description: String,
    /// Typed source evidence for this interaction estimate.
    #[builder(
        with = |sources: impl IntoIterator<Item = CandidateCostSource>| {
            canonical_candidate_cost_sources(sources)
        }
    )]
    #[serde(default)]
    pub sources: Vec<CandidateCostSource>,
}

impl CandidateTupleCost {
    /// Returns the exact weighted contribution used for capability admission.
    #[must_use]
    pub fn contribution(&self) -> i128 {
        i128::from(self.weight) * i128::from(self.value)
    }
}

fn canonical_candidate_cost_sources(
    sources: impl IntoIterator<Item = CandidateCostSource>,
) -> Vec<CandidateCostSource> {
    let mut canonical_sources = sources.into_iter().collect::<Vec<_>>();
    canonical_sources.sort();
    canonical_sources.dedup();
    canonical_sources
}

/// Generic exact-one candidate-selection problem.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct CandidateSelectionProblem {
    /// Stable problem name.
    pub name: String,
    /// Items in deterministic order.
    pub items: Vec<CandidateSelectionItem>,
    /// Hard incompatible candidate pairs.
    pub conflicts: Vec<CandidateConflict>,
    /// Soft candidate costs.
    #[serde(default)]
    pub costs: Vec<CandidateCost>,
    /// Soft k-ary tuple costs.
    #[serde(default)]
    pub tuple_costs: Vec<CandidateTupleCost>,
}

impl CandidateSelectionProblem {
    /// Creates an empty candidate-selection problem.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            items: Vec::new(),
            conflicts: Vec::new(),
            costs: Vec::new(),
            tuple_costs: Vec::new(),
        }
    }

    /// Adds an item.
    #[must_use]
    pub fn with_item(mut self, item: CandidateSelectionItem) -> Self {
        self.items.push(item);
        self
    }

    /// Adds every item from `items`.
    ///
    /// Prefer this over `with_item` in a loop: `extend` reserves once from the
    /// iterator's size hint, where the per-element form reallocates as the
    /// vector grows. Building a neighborhood is on the per-iteration repair
    /// path, so that churn is paid on every probe.
    #[must_use]
    pub fn with_items(mut self, items: impl IntoIterator<Item = CandidateSelectionItem>) -> Self {
        self.items.extend(items);
        self
    }

    /// Adds a hard candidate conflict.
    #[must_use]
    pub fn with_conflict(mut self, conflict: CandidateConflict) -> Self {
        self.conflicts.push(conflict);
        self
    }

    /// Adds every conflict from `conflicts`.
    ///
    /// Bulk counterpart to [`Self::with_conflict`]; see [`Self::with_items`]
    /// for why the bulk form is preferred.
    #[must_use]
    pub fn with_conflicts(
        mut self,
        conflicts: impl IntoIterator<Item = CandidateConflict>,
    ) -> Self {
        self.conflicts.extend(conflicts);
        self
    }

    /// Adds a soft candidate cost.
    #[must_use]
    pub fn with_cost(mut self, cost: CandidateCost) -> Self {
        self.costs.push(cost);
        self
    }

    /// Adds a soft k-ary candidate tuple cost.
    #[must_use]
    pub fn with_tuple_cost(mut self, cost: CandidateTupleCost) -> Self {
        self.tuple_costs.push(cost);
        self
    }

    /// Validates cross-reference and cost invariants before backend solving.
    ///
    /// Backends should call this before translating a problem so unsupported
    /// input produces a stable diagnostic instead of backend-specific failure
    /// behavior.
    pub fn validate(&self) -> Result<(), CandidateSelectionValidationError> {
        backend_index::CandidateSelectionIndex::new(self).map(|_index| ())
    }

    /// Computes the portable candidate-selection score for an assignment.
    pub fn score_assignment(
        &self,
        assignment: &CandidateSelectionAssignment,
    ) -> Result<MultiLevelScore, CandidateSelectionValidationError> {
        candidate_score(self, assignment)
    }

    /// Returns portable capability features required to support this problem.
    #[must_use]
    pub fn required_features(&self) -> Vec<CapabilityFeature> {
        let mut features = Vec::new();
        if !self.items.is_empty() {
            features.push(CapabilityFeature::ExactOneChoices);
        }
        if !self.conflicts.is_empty() {
            features.push(CapabilityFeature::HardConstraints);
            features.push(CapabilityFeature::CandidateConflicts);
        }
        if !self.costs.is_empty() {
            features.push(CapabilityFeature::WeightedObjective);
            features.push(CapabilityFeature::CandidateCosts);
        }
        if !self.tuple_costs.is_empty() {
            features.push(CapabilityFeature::WeightedObjective);
            features.push(CapabilityFeature::CandidateTupleCosts);
        }
        if self.costs.iter().any(|cost| cost.contribution() < 0)
            || self.tuple_costs.iter().any(|cost| cost.contribution() < 0)
        {
            features.push(CapabilityFeature::NegativeCandidateCosts);
        }
        features.sort();
        features.dedup();
        features
    }
}

/// Deterministic assignment returned by a candidate-selection backend.
///
/// Selected candidate IDs are solver evidence. A domain should apply the
/// assignment to its own state and recompute its authoritative score before
/// treating the selection as a domain result.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct CandidateSelectionAssignment {
    /// Selected candidate keyed by stable item ID.
    pub choices: BTreeMap<EntityId, EntityId>,
}

impl CandidateSelectionAssignment {
    /// Returns the selected candidate for an item.
    #[must_use]
    pub fn get<Q>(&self, item: &Q) -> Option<&EntityId>
    where
        Q: AsRef<str> + ?Sized,
    {
        self.choices.get(item.as_ref())
    }

    /// Inserts a selected candidate for an item.
    pub fn insert(&mut self, item: EntityId, candidate: EntityId) {
        self.choices.insert(item, candidate);
    }

    /// Returns whether this assignment selects the referenced candidate.
    #[must_use]
    pub fn selects(&self, reference: &CandidateRef) -> bool {
        self.get(&reference.item)
            .is_some_and(|candidate| candidate == &reference.candidate)
    }
}
