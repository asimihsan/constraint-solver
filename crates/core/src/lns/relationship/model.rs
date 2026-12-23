// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Model-derived neighborhood relationship graph evidence.

use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};

use crate::{
    ConstraintDecl, FeatureKey, ModelEntityRef, ModelIr, NeighborhoodGraphId, ObjectiveDecl,
    SourceLabel,
};

use super::{
    NeighborhoodEdge, NeighborhoodEdgeKind, NeighborhoodEdgeSource, NeighborhoodEdgeWeight,
    NeighborhoodGraph, NeighborhoodNode,
};

pub(in crate::lns::relationship) fn from_model(model: &ModelIr) -> NeighborhoodGraph {
    let mut graph = GraphBuilder::new(model.name.clone());
    add_model_nodes(&mut graph, model);
    for constraint in &model.constraints {
        add_constraint_edges(&mut graph, constraint, &[]);
    }
    add_cost_impact_edges(&mut graph, model);
    graph.finish()
}

fn add_model_nodes(graph: &mut GraphBuilder, model: &ModelIr) {
    for variable in &model.variables {
        graph.add_entity(variable.id().clone());
    }
    for item in &model.choice_items {
        let item_ref = ModelEntityRef::entity(item.id.clone());
        graph.add_entity(item_ref.clone());
        for candidate in &item.candidates {
            graph.add_edge(
                NeighborhoodEdge::new(
                    item_ref.clone(),
                    ModelEntityRef::choice_candidate(item.id.clone(), candidate.id.clone()),
                    NeighborhoodEdgeKind::FunctionalDependency,
                )
                .with_source_label("model:choice-candidate"),
            );
        }
    }
}

fn add_constraint_edges(
    graph: &mut GraphBuilder,
    constraint: &ConstraintDecl,
    inherited_sources: &[SourceLabel],
) {
    match constraint {
        ConstraintDecl::AllDifferent { variables } => add_clique_edges(
            graph,
            variables
                .iter()
                .cloned()
                .map(ModelEntityRef::entity)
                .collect(),
            NeighborhoodEdgeKind::SharedConstraint,
            constraint_sources("constraint:all-different", inherited_sources),
        ),
        ConstraintDecl::EqualsConstant { variable, .. } => graph.add_entity(variable.clone()),
        ConstraintDecl::NotEqual { left, right } => add_edge(
            graph,
            ModelEntityRef::entity(left.clone()),
            ModelEntityRef::entity(right.clone()),
            NeighborhoodEdgeKind::SharedConstraint,
            constraint_sources("constraint:not-equal", inherited_sources),
        ),
        ConstraintDecl::ExactOne { item } => graph.add_entity(item.clone()),
        ConstraintDecl::ForbiddenPair { left, right } => add_edge(
            graph,
            ModelEntityRef::from(left.clone()),
            ModelEntityRef::from(right.clone()),
            NeighborhoodEdgeKind::DomainConflict,
            constraint_sources("constraint:forbidden-pair", inherited_sources),
        ),
        ConstraintDecl::HardGroup { name, constraints } => {
            let mut nested_sources = inherited_sources.to_vec();
            nested_sources.push(SourceLabel::from(format!("constraint-group:{name}")));
            nested_sources.sort();
            nested_sources.dedup();
            for nested_constraint in constraints {
                add_constraint_edges(graph, nested_constraint, &nested_sources);
            }
        }
    }
}

fn add_cost_impact_edges(graph: &mut GraphBuilder, model: &ModelIr) {
    let mut by_feature = BTreeMap::<FeatureKey, BTreeSet<ModelEntityRef>>::new();
    for objective in &model.objective_terms {
        match objective {
            ObjectiveDecl::MinimizeAbs {
                variable, feature, ..
            } => {
                by_feature
                    .entry(feature.clone())
                    .or_default()
                    .insert(ModelEntityRef::entity(variable.clone()));
            }
            ObjectiveDecl::CandidateCost {
                candidate, feature, ..
            } => {
                by_feature
                    .entry(feature.clone())
                    .or_default()
                    .insert(ModelEntityRef::from(candidate.clone()));
            }
            ObjectiveDecl::CandidateTupleCost {
                candidates,
                feature,
                ..
            } => {
                let refs = by_feature.entry(feature.clone()).or_default();
                refs.extend(candidates.iter().cloned().map(ModelEntityRef::from));
            }
            ObjectiveDecl::Unsupported { .. } => {}
        }
    }
    for (feature, refs) in by_feature {
        add_clique_edges(
            graph,
            refs.into_iter().collect(),
            NeighborhoodEdgeKind::CostImpact,
            vec![NeighborhoodEdgeSource::cost_feature(feature)],
        );
    }
}

fn add_clique_edges(
    graph: &mut GraphBuilder,
    refs: Vec<ModelEntityRef>,
    kind: NeighborhoodEdgeKind,
    sources: Vec<NeighborhoodEdgeSource>,
) {
    for (left_index, left) in refs.iter().enumerate() {
        for right in refs.iter().skip(left_index + 1) {
            add_edge(graph, left.clone(), right.clone(), kind, sources.clone());
        }
    }
}

fn add_edge(
    graph: &mut GraphBuilder,
    left: ModelEntityRef,
    right: ModelEntityRef,
    kind: NeighborhoodEdgeKind,
    sources: Vec<NeighborhoodEdgeSource>,
) {
    let edge = sources.into_iter().fold(
        NeighborhoodEdge::new(left, right, kind),
        NeighborhoodEdge::with_source,
    );
    graph.add_edge(edge);
}

fn constraint_sources(
    label: &'static str,
    inherited_sources: &[SourceLabel],
) -> Vec<NeighborhoodEdgeSource> {
    inherited_sources
        .iter()
        .cloned()
        .chain([SourceLabel::from(label)])
        .map(NeighborhoodEdgeSource::source_label)
        .collect()
}

struct GraphBuilder {
    id: NeighborhoodGraphId,
    nodes: BTreeMap<ModelEntityRef, BTreeSet<SourceLabel>>,
    edges: BTreeMap<EdgeKey, EdgeAccumulator>,
}

impl GraphBuilder {
    fn new(id: impl Into<NeighborhoodGraphId>) -> Self {
        Self {
            id: id.into(),
            nodes: BTreeMap::new(),
            edges: BTreeMap::new(),
        }
    }

    fn add_entity(&mut self, entity: impl Into<ModelEntityRef>) {
        self.nodes.entry(entity.into()).or_default();
    }

    fn add_edge(&mut self, edge: NeighborhoodEdge) {
        self.add_entity(edge.left.clone());
        self.add_entity(edge.right.clone());
        let key = EdgeKey {
            left: edge.left,
            right: edge.right,
            kind: edge.kind,
        };
        match self.edges.entry(key) {
            Entry::Vacant(entry) => {
                entry.insert(EdgeAccumulator {
                    weight: edge.weight,
                    sources: edge.sources.into_iter().collect(),
                });
            }
            Entry::Occupied(mut entry) => {
                let accumulator = entry.get_mut();
                accumulator.weight = accumulator.weight.saturating_add(edge.weight);
                accumulator.sources.extend(edge.sources);
            }
        }
    }

    fn finish(self) -> NeighborhoodGraph {
        NeighborhoodGraph {
            id: self.id,
            nodes: self
                .nodes
                .into_iter()
                .map(|(entity, source_labels)| NeighborhoodNode {
                    entity,
                    source_labels: source_labels.into_iter().collect(),
                })
                .collect(),
            edges: self
                .edges
                .into_iter()
                .map(|(key, accumulator)| NeighborhoodEdge {
                    left: key.left,
                    right: key.right,
                    kind: key.kind,
                    weight: accumulator.weight,
                    sources: accumulator.sources.into_iter().collect(),
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct EdgeKey {
    left: ModelEntityRef,
    right: ModelEntityRef,
    kind: NeighborhoodEdgeKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct EdgeAccumulator {
    weight: NeighborhoodEdgeWeight,
    sources: BTreeSet<NeighborhoodEdgeSource>,
}
