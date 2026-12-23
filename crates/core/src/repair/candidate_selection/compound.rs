// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Compound candidate-selection repair helpers.

use serde::{Deserialize, Serialize};

use crate::{
    CandidateConflict, CandidateCost, CandidateRef, CandidateSelectionCandidate,
    CandidateSelectionItem, CandidateSelectionProblem, EntityId, RegionKey, SourceLabel,
};

/// Metadata for one compound candidate-selection choice.
///
/// The [`CandidateRef`] is the backend decision item and candidate. The
/// `changed_entities` are domain entities that may be mutated if the candidate
/// is selected. A no-op candidate can use an empty `changed_entities` list, but
/// synthetic decision scopes must still provide metadata for every candidate so
/// the domain/decision boundary remains explicit.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CompoundRepairCandidate {
    /// Candidate-selection item/candidate chosen by the repair backend.
    pub candidate: CandidateRef,
    /// Domain entities changed if this candidate is applied.
    pub changed_entities: Vec<EntityId>,
    /// Domain-neutral source labels for candidate provenance.
    #[serde(default)]
    pub source_labels: Vec<SourceLabel>,
    /// Domain-neutral dirty regions touched by this candidate.
    #[serde(default)]
    pub dirty_regions: Vec<RegionKey>,
}

impl CompoundRepairCandidate {
    /// Creates compound metadata for one candidate-selection choice.
    #[must_use]
    pub const fn new(candidate: CandidateRef, changed_entities: Vec<EntityId>) -> Self {
        Self {
            candidate,
            changed_entities,
            source_labels: Vec::new(),
            dirty_regions: Vec::new(),
        }
    }

    /// Adds a source label.
    #[must_use]
    pub fn with_source_label(mut self, label: impl Into<SourceLabel>) -> Self {
        self.source_labels.push(label.into());
        self
    }

    /// Adds a dirty region.
    #[must_use]
    pub fn with_dirty_region(mut self, region: impl Into<RegionKey>) -> Self {
        self.dirty_regions.push(region.into());
        self
    }
}

/// One exact-one decision item in a compound candidate-selection repair model.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CompoundRepairDecisionGroup {
    /// Candidate-selection decision item assigned by the backend.
    pub item: EntityId,
    /// Candidate metadata for choices available on this item.
    pub candidates: Vec<CompoundRepairCandidate>,
}

impl CompoundRepairDecisionGroup {
    /// Creates an empty decision group.
    #[must_use]
    pub fn new(item: impl Into<EntityId>) -> Self {
        Self {
            item: item.into(),
            candidates: Vec::new(),
        }
    }

    /// Adds a candidate with changed-domain-entity metadata.
    #[must_use]
    pub fn with_candidate(
        mut self,
        candidate: impl Into<EntityId>,
        changed_entities: Vec<EntityId>,
    ) -> Self {
        let reference = CandidateRef::new(self.item.clone(), candidate.into());
        self.candidates
            .push(CompoundRepairCandidate::new(reference, changed_entities));
        self
    }

    /// Adds fully specified candidate metadata.
    #[must_use]
    pub fn with_candidate_metadata(mut self, candidate: CompoundRepairCandidate) -> Self {
        self.candidates.push(candidate);
        self
    }

    fn candidate_options(&self) -> Vec<CandidateSelectionCandidate> {
        self.candidates
            .iter()
            .map(|candidate| {
                CandidateSelectionCandidate::new(candidate.candidate.candidate.clone())
            })
            .collect()
    }
}

/// Candidate-selection model plus compound candidate metadata.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CompoundRepairSelection {
    /// Backend-neutral candidate-selection model.
    pub problem: CandidateSelectionProblem,
    /// Metadata keyed by candidate reference.
    pub candidates: Vec<CompoundRepairCandidate>,
}

impl CompoundRepairSelection {
    /// Returns decision item IDs in deterministic problem order.
    #[must_use]
    pub fn decision_items(&self) -> Vec<EntityId> {
        self.problem
            .items
            .iter()
            .map(|item| item.id.clone())
            .collect()
    }
}

/// Builder for compound candidate-selection repair models.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompoundRepairSelectionBuilder {
    name: String,
    groups: Vec<CompoundRepairDecisionGroup>,
    conflicts: Vec<CandidateConflict>,
    costs: Vec<CandidateCost>,
}

impl CompoundRepairSelectionBuilder {
    /// Creates a compound repair model builder.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            groups: Vec::new(),
            conflicts: Vec::new(),
            costs: Vec::new(),
        }
    }

    /// Adds one exact-one decision group.
    #[must_use]
    pub fn with_group(mut self, group: CompoundRepairDecisionGroup) -> Self {
        self.groups.push(group);
        self
    }

    /// Adds a hard conflict between candidate choices.
    #[must_use]
    pub fn with_conflict(mut self, conflict: CandidateConflict) -> Self {
        self.conflicts.push(conflict);
        self
    }

    /// Adds a unary soft cost for one candidate choice.
    #[must_use]
    pub fn with_cost(mut self, cost: CandidateCost) -> Self {
        self.costs.push(cost);
        self
    }

    /// Builds the model and metadata for later repair-assembly validation.
    #[must_use]
    pub fn build(self) -> CompoundRepairSelection {
        let mut problem = CandidateSelectionProblem::new(self.name);
        let mut candidates = Vec::new();
        for group in self.groups {
            let candidate_options = group.candidate_options();
            problem = problem.with_item(CandidateSelectionItem::new(group.item, candidate_options));
            candidates.extend(group.candidates);
        }
        for conflict in self.conflicts {
            problem = problem.with_conflict(conflict);
        }
        for cost in self.costs {
            problem = problem.with_cost(cost);
        }
        CompoundRepairSelection {
            problem,
            candidates,
        }
    }
}
