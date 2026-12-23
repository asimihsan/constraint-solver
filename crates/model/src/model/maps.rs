// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Source and output maps for normalized models.

use std::{borrow::Cow, collections::BTreeSet, fmt};

use serde::{Deserialize, Serialize};

pub use crate::ids::ModelSourceId;
use crate::{CandidateRef, EntityId};

/// Stable reference to a normalized model entity.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum ModelEntityRef {
    /// Variable or choice-item ID. Candidate IDs are not globally unique.
    Entity(EntityId),
    /// Choice candidate scoped to its owning item.
    ChoiceCandidate(CandidateRef),
}

impl ModelEntityRef {
    /// Creates a variable or choice-item reference.
    #[must_use]
    pub fn entity(id: impl Into<EntityId>) -> Self {
        Self::Entity(id.into())
    }

    /// Creates a scoped choice-candidate reference.
    #[must_use]
    pub fn choice_candidate(item: impl Into<EntityId>, candidate: impl Into<EntityId>) -> Self {
        Self::ChoiceCandidate(CandidateRef::new(item, candidate))
    }

    pub(crate) fn entity_ids(&self) -> Vec<EntityId> {
        match self {
            Self::Entity(id) => vec![id.clone()],
            Self::ChoiceCandidate(candidate) => {
                vec![candidate.item.clone(), candidate.candidate.clone()]
            }
        }
    }

    pub(crate) fn matches_entities(&self, entity_ids: &[EntityId]) -> bool {
        match self {
            Self::Entity(id) => entity_ids.contains(id),
            Self::ChoiceCandidate(candidate) => {
                entity_ids.contains(&candidate.item) && entity_ids.contains(&candidate.candidate)
            }
        }
    }
}

impl From<EntityId> for ModelEntityRef {
    fn from(value: EntityId) -> Self {
        Self::entity(value)
    }
}

impl From<&str> for ModelEntityRef {
    fn from(value: &str) -> Self {
        Self::entity(value)
    }
}

impl From<String> for ModelEntityRef {
    fn from(value: String) -> Self {
        Self::entity(value)
    }
}

impl From<Cow<'_, str>> for ModelEntityRef {
    fn from(value: Cow<'_, str>) -> Self {
        Self::entity(value)
    }
}

impl From<CandidateRef> for ModelEntityRef {
    fn from(value: CandidateRef) -> Self {
        Self::ChoiceCandidate(value)
    }
}

impl fmt::Display for ModelEntityRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Entity(id) => write!(f, "{id}"),
            Self::ChoiceCandidate(candidate) => {
                write!(f, "{}:{}", candidate.item, candidate.candidate)
            }
        }
    }
}

/// A provenance edge from domain source data to one normalized model entity.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct SourceMapEntry {
    /// Stable source identifier supplied by the domain adapter.
    pub source: ModelSourceId,
    /// Stable model entity described by the source.
    pub target: ModelEntityRef,
    /// Human-readable source label for diagnostics.
    pub label: String,
}

impl SourceMapEntry {
    /// Creates a provenance entry.
    #[must_use]
    pub fn new(
        source: impl Into<ModelSourceId>,
        target: impl Into<ModelEntityRef>,
        label: impl Into<String>,
    ) -> Self {
        Self {
            source: source.into(),
            target: target.into(),
            label: label.into(),
        }
    }
}

/// Deterministic provenance map for normalized model entities.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct SourceMap {
    /// Provenance entries in deterministic order.
    pub entries: Vec<SourceMapEntry>,
}

impl SourceMap {
    /// Adds a provenance entry.
    pub fn push(&mut self, entry: SourceMapEntry) {
        self.entries.push(entry);
    }

    pub(crate) fn source_ids_for_entities(&self, entity_ids: &[EntityId]) -> Vec<ModelSourceId> {
        let mut source_ids = BTreeSet::new();
        for entry in &self.entries {
            if entry.target.matches_entities(entity_ids) {
                source_ids.insert(entry.source.clone());
            }
        }
        source_ids.into_iter().collect()
    }

    pub(crate) fn normalize(&mut self) {
        self.entries.sort();
    }
}

/// Mapping from public domain IDs to normalized model IDs.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct OutputMapEntry {
    /// Public ID visible to the domain adapter.
    pub public_id: EntityId,
    /// Normalized model ID used by solver reports before backend lowering.
    pub normalized_id: ModelEntityRef,
}

impl OutputMapEntry {
    /// Creates an output mapping entry.
    #[must_use]
    pub fn new(public_id: impl Into<EntityId>, normalized_id: impl Into<ModelEntityRef>) -> Self {
        Self {
            public_id: public_id.into(),
            normalized_id: normalized_id.into(),
        }
    }
}

/// Deterministic map from public IDs to normalized model IDs.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct OutputMap {
    /// Output mapping entries in deterministic order.
    pub entries: Vec<OutputMapEntry>,
}

impl OutputMap {
    /// Adds an output mapping entry.
    pub fn push(&mut self, entry: OutputMapEntry) {
        self.entries.push(entry);
    }

    pub(crate) fn normalize(&mut self) {
        self.entries.sort();
    }
}
