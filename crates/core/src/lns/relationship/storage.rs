// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic graph storage helpers.

use serde::{Deserialize, Deserializer};

use crate::{ModelEntityRef, NeighborhoodGraphId};

use super::{NeighborhoodEdge, NeighborhoodGraph, NeighborhoodNode};

pub(in crate::lns::relationship) fn upsert_node(
    nodes: &mut Vec<NeighborhoodNode>,
    node: NeighborhoodNode,
) {
    let normalized_node = node.normalized();
    if let Some(existing) = nodes
        .iter_mut()
        .find(|existing| existing.entity == normalized_node.entity)
    {
        existing.source_labels.extend(normalized_node.source_labels);
        existing.source_labels.sort();
        existing.source_labels.dedup();
    } else {
        nodes.push(normalized_node);
    }
    nodes.sort();
}

pub(in crate::lns::relationship) fn upsert_edge(
    edges: &mut Vec<NeighborhoodEdge>,
    edge: NeighborhoodEdge,
) {
    let normalized_edge = edge.normalized();
    if let Some(existing) = edges.iter_mut().find(|existing| {
        existing.left == normalized_edge.left
            && existing.right == normalized_edge.right
            && existing.kind == normalized_edge.kind
    }) {
        existing.weight = existing.weight.saturating_add(normalized_edge.weight);
        existing.sources.extend(normalized_edge.sources);
        existing.sources.sort();
        existing.sources.dedup();
    } else {
        edges.push(normalized_edge);
    }
    edges.sort();
}

pub(in crate::lns::relationship) fn canonical_endpoints(
    left: ModelEntityRef,
    right: ModelEntityRef,
) -> (ModelEntityRef, ModelEntityRef) {
    if right < left {
        (right, left)
    } else {
        (left, right)
    }
}

impl<'de> Deserialize<'de> for NeighborhoodGraph {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = NeighborhoodGraphWire::deserialize(deserializer)?;
        let mut graph = Self::new(wire.id);
        for node in wire.nodes {
            graph.add_node(node);
        }
        for edge in wire.edges {
            graph.add_edge(edge);
        }
        Ok(graph)
    }
}

#[derive(Deserialize)]
struct NeighborhoodGraphWire {
    id: NeighborhoodGraphId,
    nodes: Vec<NeighborhoodNode>,
    edges: Vec<NeighborhoodEdge>,
}
