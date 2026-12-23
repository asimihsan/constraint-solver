// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::panic,
    reason = "Contract tests use explicit panic branches for unexpected setup failures."
)]

//! Neighborhood relationship graph contract tests.

use std::num::NonZeroU32;

use constraint_solver_core::{
    CandidateRef, ModelBuilder, ModelEntityRef, NeighborhoodAnalysis, NeighborhoodEdge,
    NeighborhoodEdgeKind, NeighborhoodEdgeKindCount, NeighborhoodEdgeSource,
    NeighborhoodEdgeWeight, NeighborhoodGraph, NeighborhoodNode,
};
use serde_json::Value;

fn candidate(item: &str, candidate: &str) -> CandidateRef {
    CandidateRef::new(item, candidate)
}

#[test]
fn model_relationship_graph_is_deterministic_for_equivalent_models() {
    let left = diagram_model_a();
    let right = diagram_model_b();

    let left_graph = NeighborhoodGraph::from_model(&left);
    let right_graph = NeighborhoodGraph::from_model(&right);

    assert_eq!(left_graph, right_graph);
    assert!(left_graph.has_edge(
        ModelEntityRef::entity("label-var:x"),
        ModelEntityRef::entity("route-var:x"),
        NeighborhoodEdgeKind::SharedConstraint,
    ));
    assert!(left_graph.has_edge(
        ModelEntityRef::choice_candidate("label:x", "east"),
        ModelEntityRef::choice_candidate("route:x", "direct"),
        NeighborhoodEdgeKind::DomainConflict,
    ));
    assert!(left_graph.has_edge(
        ModelEntityRef::choice_candidate("label:x", "east"),
        ModelEntityRef::choice_candidate("route:x", "detour"),
        NeighborhoodEdgeKind::CostImpact,
    ));
    assert!(left_graph.has_edge(
        ModelEntityRef::entity("label:x"),
        ModelEntityRef::choice_candidate("label:x", "east"),
        NeighborhoodEdgeKind::FunctionalDependency,
    ));
    let dependency = edge_between(
        &left_graph,
        ModelEntityRef::entity("label:x"),
        ModelEntityRef::choice_candidate("label:x", "east"),
        NeighborhoodEdgeKind::FunctionalDependency,
    );
    assert_eq!(dependency.weight.get(), 1);
    assert_eq!(
        dependency.sources,
        vec![NeighborhoodEdgeSource::source_label(
            "model:choice-candidate"
        )]
    );

    let cost_edge = edge_between(
        &left_graph,
        ModelEntityRef::choice_candidate("label:x", "east"),
        ModelEntityRef::choice_candidate("route:x", "detour"),
        NeighborhoodEdgeKind::CostImpact,
    );
    assert_eq!(
        cost_edge.sources,
        vec![NeighborhoodEdgeSource::cost_feature(
            "shared-visual-pressure"
        )]
    );
}

#[test]
fn relationship_graph_reports_analysis_and_serializes_stably() {
    let graph = manual_graph();
    let analysis = graph.analysis();
    let encoded = serde_json::to_string(&graph).expect("graph serializes");
    let decoded: NeighborhoodGraph = serde_json::from_str(&encoded).expect("graph deserializes");
    let analysis_encoded = serde_json::to_string(&analysis).expect("analysis serializes");
    let analysis_decoded: NeighborhoodAnalysis =
        serde_json::from_str(&analysis_encoded).expect("analysis deserializes");

    assert_eq!(decoded, graph);
    assert_eq!(analysis_decoded, analysis);
    assert_eq!(analysis.node_count, 4);
    assert_eq!(analysis.edge_count, 3);
    assert_eq!(
        analysis.kind_counts,
        vec![
            NeighborhoodEdgeKindCount {
                kind: NeighborhoodEdgeKind::DomainConflict,
                count: 1,
            },
            NeighborhoodEdgeKindCount {
                kind: NeighborhoodEdgeKind::DirtyRegion,
                count: 1,
            },
            NeighborhoodEdgeKindCount {
                kind: NeighborhoodEdgeKind::SourceLabel,
                count: 1,
            },
        ],
    );
    assert_eq!(
        analysis.isolated_nodes,
        vec![ModelEntityRef::entity("isolated")]
    );
}

#[test]
fn domain_edges_merge_weight_and_typed_sources_without_string_parsing() {
    let graph = manual_graph();
    let report = graph.relationships_for("label");

    assert_eq!(report.relationships.len(), 2);
    let route_relation = report
        .relationships
        .iter()
        .find(|relationship| relationship.peer == ModelEntityRef::entity("route"))
        .expect("label should relate to route");
    assert_eq!(route_relation.kind, NeighborhoodEdgeKind::DomainConflict);
    assert_eq!(route_relation.weight.get(), 5);
    assert!(
        route_relation
            .sources
            .contains(&NeighborhoodEdgeSource::source_label(
                "domain:label-route-conflict"
            ))
    );
    assert!(
        route_relation
            .sources
            .contains(&NeighborhoodEdgeSource::source_label(
                "domain:duplicate-conflict"
            ))
    );

    let context_relation = report
        .relationships
        .iter()
        .find(|relationship| relationship.peer == ModelEntityRef::entity("context"))
        .expect("label should relate to context");
    assert_eq!(context_relation.kind, NeighborhoodEdgeKind::SourceLabel);
    assert!(
        context_relation
            .sources
            .contains(&NeighborhoodEdgeSource::source_label(
                "placement-options:generated"
            ))
    );
}

#[test]
fn graph_ingestion_normalizes_public_node_and_edge_literals() {
    let mut graph = NeighborhoodGraph::new("raw-literals");
    graph.add_node(NeighborhoodNode {
        entity: ModelEntityRef::entity("label"),
        source_labels: vec![
            "placement-options:generated".into(),
            "domain:diagram".into(),
            "placement-options:generated".into(),
        ],
    });
    graph.add_edge(NeighborhoodEdge {
        left: ModelEntityRef::entity("route"),
        right: ModelEntityRef::entity("label"),
        kind: NeighborhoodEdgeKind::DomainConflict,
        weight: weight(1),
        sources: vec![
            NeighborhoodEdgeSource::source_label("domain:label-route-conflict"),
            NeighborhoodEdgeSource::source_label("domain:duplicate-conflict"),
            NeighborhoodEdgeSource::source_label("domain:label-route-conflict"),
        ],
    });

    assert!(graph.has_edge("route", "label", NeighborhoodEdgeKind::DomainConflict));
    assert_eq!(
        graph.nodes()[0].source_labels,
        vec![
            "domain:diagram".into(),
            "placement-options:generated".into()
        ],
    );
    let edge = edge_between(
        &graph,
        ModelEntityRef::entity("label"),
        ModelEntityRef::entity("route"),
        NeighborhoodEdgeKind::DomainConflict,
    );
    assert_eq!(edge.left, ModelEntityRef::entity("label"));
    assert_eq!(edge.right, ModelEntityRef::entity("route"));
    assert_eq!(
        edge.sources,
        vec![
            NeighborhoodEdgeSource::source_label("domain:duplicate-conflict"),
            NeighborhoodEdgeSource::source_label("domain:label-route-conflict"),
        ],
    );

    let decoded: NeighborhoodGraph =
        serde_json::from_value(noncanonical_graph_json(&graph)).expect("graph deserializes");
    let decoded_edge = edge_between(
        &decoded,
        ModelEntityRef::entity("label"),
        ModelEntityRef::entity("route"),
        NeighborhoodEdgeKind::DomainConflict,
    );
    assert_eq!(decoded_edge.left, ModelEntityRef::entity("label"));
    assert_eq!(decoded_edge.right, ModelEntityRef::entity("route"));
    assert_eq!(decoded_edge.sources, edge.sources);
}

fn manual_graph() -> NeighborhoodGraph {
    NeighborhoodGraph::new("manual")
        .with_node(NeighborhoodNode::new("label").with_source_label("placement-options:generated"))
        .with_entity("isolated")
        .with_edge(
            NeighborhoodEdge::new("route", "label", NeighborhoodEdgeKind::DomainConflict)
                .with_weight(weight(2))
                .with_source_label("domain:label-route-conflict"),
        )
        .with_edge(
            NeighborhoodEdge::new("label", "route", NeighborhoodEdgeKind::DomainConflict)
                .with_weight(weight(3))
                .with_source_label("domain:duplicate-conflict"),
        )
        .with_edge(
            NeighborhoodEdge::new("label", "context", NeighborhoodEdgeKind::SourceLabel)
                .with_source_label("placement-options:generated"),
        )
        .with_edge(
            NeighborhoodEdge::new("route", "context", NeighborhoodEdgeKind::DirtyRegion)
                .with_dirty_region("region:label-route-corridor"),
        )
}

fn weight(value: u32) -> NeighborhoodEdgeWeight {
    let Some(non_zero) = NonZeroU32::new(value) else {
        panic!("weight should be non-zero");
    };
    NeighborhoodEdgeWeight::new(non_zero)
}

fn edge_between(
    graph: &NeighborhoodGraph,
    left: ModelEntityRef,
    right: ModelEntityRef,
    kind: NeighborhoodEdgeKind,
) -> &NeighborhoodEdge {
    let Some(edge) = graph.edges().iter().find(|edge| {
        edge.kind == kind
            && ((edge.left == left && edge.right == right)
                || (edge.left == right && edge.right == left))
    }) else {
        panic!("expected graph edge to exist");
    };
    edge
}

fn noncanonical_graph_json(graph: &NeighborhoodGraph) -> Value {
    let Ok(mut value) = serde_json::to_value(graph) else {
        panic!("graph should serialize");
    };
    let Some(edges) = value.get_mut("edges").and_then(Value::as_array_mut) else {
        panic!("graph json should contain edges");
    };
    let Some(edge) = edges.first_mut() else {
        panic!("graph json should contain one edge");
    };
    let Ok(left) = serde_json::to_value(ModelEntityRef::entity("route")) else {
        panic!("entity should serialize");
    };
    let Ok(right) = serde_json::to_value(ModelEntityRef::entity("label")) else {
        panic!("entity should serialize");
    };
    edge["left"] = left;
    edge["right"] = right;

    let Some(sources) = edge.get_mut("sources").and_then(Value::as_array_mut) else {
        panic!("edge json should contain sources");
    };
    sources.reverse();
    let Some(duplicate) = sources.first().cloned() else {
        panic!("edge json should contain one source");
    };
    sources.push(duplicate);
    value
}

fn diagram_model_a() -> constraint_solver_core::ModelIr {
    let mut builder = ModelBuilder::new("diagram-relationship");
    builder
        .add_bool_variable("route-var:x")
        .add_bool_variable("label-var:x")
        .add_not_equal("label-var:x", "route-var:x")
        .add_choice_item("label:x", ["east", "west"])
        .add_choice_item("route:x", ["direct", "detour"])
        .add_exact_one("label:x")
        .add_exact_one("route:x")
        .add_forbidden_pair(candidate("label:x", "east"), candidate("route:x", "direct"))
        .add_candidate_cost(
            candidate("label:x", "east"),
            "shared-visual-pressure",
            1,
            5,
            "label pressure",
        )
        .add_candidate_cost(
            candidate("route:x", "detour"),
            "shared-visual-pressure",
            1,
            3,
            "route pressure",
        );
    finish_model(builder)
}

fn diagram_model_b() -> constraint_solver_core::ModelIr {
    let mut builder = ModelBuilder::new("diagram-relationship");
    builder
        .add_choice_item("route:x", ["detour", "direct"])
        .add_choice_item("label:x", ["west", "east"])
        .add_bool_variable("label-var:x")
        .add_bool_variable("route-var:x")
        .add_candidate_cost(
            candidate("route:x", "detour"),
            "shared-visual-pressure",
            1,
            3,
            "route pressure",
        )
        .add_candidate_cost(
            candidate("label:x", "east"),
            "shared-visual-pressure",
            1,
            5,
            "label pressure",
        )
        .add_forbidden_pair(candidate("route:x", "direct"), candidate("label:x", "east"))
        .add_exact_one("route:x")
        .add_exact_one("label:x")
        .add_not_equal("route-var:x", "label-var:x");
    finish_model(builder)
}

fn finish_model(builder: ModelBuilder) -> constraint_solver_core::ModelIr {
    let Ok(model) = builder.finish() else {
        panic!("expected model to validate");
    };
    model
}
