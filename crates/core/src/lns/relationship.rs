// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Static relationship evidence for LNS neighborhoods.

use std::{collections::BTreeMap, num::NonZeroU32};

use serde::{Deserialize, Serialize};

use crate::{FeatureKey, ModelEntityRef, ModelIr, NeighborhoodGraphId, RegionKey, SourceLabel};

#[path = "relationship/model.rs"]
mod model;
#[path = "relationship/storage.rs"]
mod storage;

use storage::{canonical_endpoints, upsert_edge, upsert_node};

/// A deterministic static relationship graph over public domain entities.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct NeighborhoodGraph {
    /// Stable graph identifier for reports and downstream selector evidence.
    id: NeighborhoodGraphId,
    /// Public entity nodes in deterministic order.
    nodes: Vec<NeighborhoodNode>,
    /// Typed relationship edges in deterministic order.
    edges: Vec<NeighborhoodEdge>,
}

impl NeighborhoodGraph {
    /// Creates an empty neighborhood graph.
    #[must_use]
    pub fn new(id: impl Into<NeighborhoodGraphId>) -> Self {
        Self {
            id: id.into(),
            nodes: Vec::new(),
            edges: Vec::new(),
        }
    }

    /// Derives static relationship evidence from a normalized model IR.
    #[must_use]
    pub fn from_model(model: &ModelIr) -> Self {
        model::from_model(model)
    }

    /// Returns the stable graph identifier.
    #[must_use]
    pub const fn id(&self) -> &NeighborhoodGraphId {
        &self.id
    }

    /// Returns public entity nodes in deterministic order.
    #[must_use]
    pub const fn nodes(&self) -> &[NeighborhoodNode] {
        self.nodes.as_slice()
    }

    /// Returns typed relationship edges in deterministic order.
    #[must_use]
    pub const fn edges(&self) -> &[NeighborhoodEdge] {
        self.edges.as_slice()
    }

    /// Adds or merges a public entity node.
    pub fn add_node(&mut self, node: NeighborhoodNode) {
        upsert_node(&mut self.nodes, node.normalized());
    }

    /// Adds or merges a public entity node.
    #[must_use]
    pub fn with_node(mut self, node: NeighborhoodNode) -> Self {
        self.add_node(node);
        self
    }

    /// Adds or merges a public model entity with no additional provenance
    /// labels.
    pub fn add_entity(&mut self, entity: impl Into<ModelEntityRef>) {
        self.add_node(NeighborhoodNode::new(entity));
    }

    /// Adds or merges a public model entity with no additional provenance
    /// labels.
    #[must_use]
    pub fn with_entity(self, entity: impl Into<ModelEntityRef>) -> Self {
        self.with_node(NeighborhoodNode::new(entity))
    }

    /// Adds or merges a relationship edge and its endpoint nodes.
    pub fn add_edge(&mut self, edge: NeighborhoodEdge) {
        let normalized_edge = edge.normalized();
        upsert_node(
            &mut self.nodes,
            NeighborhoodNode::new(normalized_edge.left.clone()),
        );
        upsert_node(
            &mut self.nodes,
            NeighborhoodNode::new(normalized_edge.right.clone()),
        );
        upsert_edge(&mut self.edges, normalized_edge);
    }

    /// Adds or merges a relationship edge and its endpoint nodes.
    #[must_use]
    pub fn with_edge(mut self, edge: NeighborhoodEdge) -> Self {
        self.add_edge(edge);
        self
    }

    /// Returns deterministic graph-level evidence for selectors and reports.
    #[must_use]
    pub fn analysis(&self) -> NeighborhoodAnalysis {
        let mut kind_counts = BTreeMap::<NeighborhoodEdgeKind, usize>::new();
        let mut degree = self
            .nodes
            .iter()
            .map(|node| (node.entity.clone(), 0_usize))
            .collect::<BTreeMap<_, _>>();
        for edge in &self.edges {
            *kind_counts.entry(edge.kind).or_default() += 1;
            *degree.entry(edge.left.clone()).or_default() += 1;
            *degree.entry(edge.right.clone()).or_default() += 1;
        }
        NeighborhoodAnalysis {
            graph: self.id.clone(),
            node_count: self.nodes.len(),
            edge_count: self.edges.len(),
            kind_counts: kind_counts
                .into_iter()
                .map(|(kind, count)| NeighborhoodEdgeKindCount { kind, count })
                .collect(),
            isolated_nodes: degree
                .into_iter()
                .filter_map(|(entity, count)| (count == 0).then_some(entity))
                .collect(),
        }
    }

    /// Returns typed relationship evidence for one public entity.
    #[must_use]
    pub fn relationships_for(
        &self,
        entity: impl Into<ModelEntityRef>,
    ) -> NeighborhoodRelationshipReport {
        let entity_ref = entity.into();
        let relationships = self
            .edges
            .iter()
            .filter_map(|edge| edge.relationship_for(&entity_ref))
            .collect();
        NeighborhoodRelationshipReport {
            graph: self.id.clone(),
            entity: entity_ref,
            relationships,
        }
    }

    /// Returns whether a typed relationship exists between two public entities.
    #[must_use]
    pub fn has_edge(
        &self,
        left: impl Into<ModelEntityRef>,
        right: impl Into<ModelEntityRef>,
        kind: NeighborhoodEdgeKind,
    ) -> bool {
        let (left_ref, right_ref) = canonical_endpoints(left.into(), right.into());
        self.edges
            .iter()
            .any(|edge| edge.left == left_ref && edge.right == right_ref && edge.kind == kind)
    }
}

/// A public entity represented in a neighborhood relationship graph.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct NeighborhoodNode {
    /// Stable public entity ID.
    pub entity: ModelEntityRef,
    /// Domain source labels explaining why the node appears in the graph.
    pub source_labels: Vec<SourceLabel>,
}

impl NeighborhoodNode {
    /// Creates a graph node for one public entity.
    #[must_use]
    pub fn new(entity: impl Into<ModelEntityRef>) -> Self {
        Self {
            entity: entity.into(),
            source_labels: Vec::new(),
        }
    }

    /// Adds a domain source label to this node.
    #[must_use]
    pub fn with_source_label(mut self, label: impl Into<SourceLabel>) -> Self {
        self.source_labels.push(label.into());
        self.source_labels.sort();
        self.source_labels.dedup();
        self
    }

    fn normalized(mut self) -> Self {
        self.source_labels.sort();
        self.source_labels.dedup();
        self
    }
}

/// One typed relationship between two public entities.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct NeighborhoodEdge {
    /// Canonical first endpoint.
    pub left: ModelEntityRef,
    /// Canonical second endpoint.
    pub right: ModelEntityRef,
    /// Relationship family.
    pub kind: NeighborhoodEdgeKind,
    /// Deterministic non-zero relationship weight.
    pub weight: NeighborhoodEdgeWeight,
    /// Typed provenance for why this edge exists.
    pub sources: Vec<NeighborhoodEdgeSource>,
}

impl NeighborhoodEdge {
    /// Creates an unweighted edge between two public entities.
    #[must_use]
    pub fn new(
        left: impl Into<ModelEntityRef>,
        right: impl Into<ModelEntityRef>,
        kind: NeighborhoodEdgeKind,
    ) -> Self {
        let (left_ref, right_ref) = canonical_endpoints(left.into(), right.into());
        Self {
            left: left_ref,
            right: right_ref,
            kind,
            weight: NeighborhoodEdgeWeight::one(),
            sources: Vec::new(),
        }
    }

    /// Sets the deterministic relationship weight.
    #[must_use]
    pub const fn with_weight(mut self, weight: NeighborhoodEdgeWeight) -> Self {
        self.weight = weight;
        self
    }

    /// Adds typed source evidence for why this edge exists.
    #[must_use]
    pub fn with_source(mut self, source: NeighborhoodEdgeSource) -> Self {
        self.sources.push(source);
        self.sources.sort();
        self.sources.dedup();
        self
    }

    /// Adds a domain source label for why this edge exists.
    #[must_use]
    pub fn with_source_label(self, label: impl Into<SourceLabel>) -> Self {
        self.with_source(NeighborhoodEdgeSource::source_label(label))
    }

    /// Adds dirty-region evidence for why this edge exists.
    #[must_use]
    pub fn with_dirty_region(self, region: impl Into<RegionKey>) -> Self {
        self.with_source(NeighborhoodEdgeSource::dirty_region(region))
    }

    /// Adds cost-feature evidence for why this edge exists.
    #[must_use]
    pub fn with_cost_feature(self, feature: impl Into<FeatureKey>) -> Self {
        self.with_source(NeighborhoodEdgeSource::cost_feature(feature))
    }

    fn relationship_for(&self, entity: &ModelEntityRef) -> Option<NeighborhoodRelationship> {
        let peer = if &self.left == entity {
            self.right.clone()
        } else if &self.right == entity {
            self.left.clone()
        } else {
            return None;
        };
        Some(NeighborhoodRelationship {
            peer,
            kind: self.kind,
            weight: self.weight,
            sources: self.sources.clone(),
        })
    }

    fn normalized(mut self) -> Self {
        let (left, right) = canonical_endpoints(self.left, self.right);
        self.left = left;
        self.right = right;
        self.sources.sort();
        self.sources.dedup();
        self
    }
}

/// Static relationship families used by selectors and observability.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NeighborhoodEdgeKind {
    /// Entities participate in one hard constraint or hard-constraint group.
    SharedConstraint,
    /// One entity is functionally dependent on another.
    FunctionalDependency,
    /// Entities share a soft-cost feature or objective impact.
    CostImpact,
    /// Domain evidence says the entities conflict.
    DomainConflict,
    /// Entities are connected through an incrementally dirty region.
    DirtyRegion,
    /// Entities came from a common domain-provided source stream.
    SourceLabel,
}

/// Deterministic non-zero relationship strength.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NeighborhoodEdgeWeight(NonZeroU32);

impl NeighborhoodEdgeWeight {
    /// Creates a non-zero relationship weight.
    #[must_use]
    pub const fn new(value: NonZeroU32) -> Self {
        Self(value)
    }

    /// Creates the default unit relationship weight.
    #[must_use]
    pub const fn one() -> Self {
        Self(NonZeroU32::MIN)
    }

    /// Returns the numeric relationship weight.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0.get()
    }

    pub(in crate::lns::relationship) const fn saturating_add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.get()))
    }
}

impl Default for NeighborhoodEdgeWeight {
    fn default() -> Self {
        Self::one()
    }
}

/// Typed provenance for one graph edge.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NeighborhoodEdgeSource {
    /// Domain source stream that generated or explained this relationship.
    SourceLabel {
        /// Stable source label.
        label: SourceLabel,
    },
    /// Dirty region shared by both endpoints.
    DirtyRegion {
        /// Stable dirty-region key.
        region: RegionKey,
    },
    /// Soft-cost feature shared by both endpoints.
    CostFeature {
        /// Stable score or objective feature.
        feature: FeatureKey,
    },
}

impl NeighborhoodEdgeSource {
    /// Creates source-label edge provenance.
    #[must_use]
    pub fn source_label(label: impl Into<SourceLabel>) -> Self {
        Self::SourceLabel {
            label: label.into(),
        }
    }

    /// Creates dirty-region edge provenance.
    #[must_use]
    pub fn dirty_region(region: impl Into<RegionKey>) -> Self {
        Self::DirtyRegion {
            region: region.into(),
        }
    }

    /// Creates cost-feature edge provenance.
    #[must_use]
    pub fn cost_feature(feature: impl Into<FeatureKey>) -> Self {
        Self::CostFeature {
            feature: feature.into(),
        }
    }
}

/// Graph-level deterministic relationship summary.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NeighborhoodAnalysis {
    /// Graph being analyzed.
    pub graph: NeighborhoodGraphId,
    /// Number of graph nodes.
    pub node_count: usize,
    /// Number of graph edges.
    pub edge_count: usize,
    /// Edge counts grouped by relationship kind.
    pub kind_counts: Vec<NeighborhoodEdgeKindCount>,
    /// Nodes with no relationship edges.
    pub isolated_nodes: Vec<ModelEntityRef>,
}

/// Count of one relationship kind in a graph.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct NeighborhoodEdgeKindCount {
    /// Relationship kind.
    pub kind: NeighborhoodEdgeKind,
    /// Number of edges of that kind.
    pub count: usize,
}

/// Typed selector/report evidence for one entity's graph relationships.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NeighborhoodRelationshipReport {
    /// Graph used for the relationship lookup.
    pub graph: NeighborhoodGraphId,
    /// Entity whose relationships were requested.
    pub entity: ModelEntityRef,
    /// Relationships adjacent to the entity.
    pub relationships: Vec<NeighborhoodRelationship>,
}

/// One adjacent relationship from an entity to a peer.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct NeighborhoodRelationship {
    /// Adjacent public entity.
    pub peer: ModelEntityRef,
    /// Relationship family.
    pub kind: NeighborhoodEdgeKind,
    /// Relationship weight.
    pub weight: NeighborhoodEdgeWeight,
    /// Typed provenance for the relationship.
    pub sources: Vec<NeighborhoodEdgeSource>,
}
