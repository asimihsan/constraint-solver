// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Universally quantified laws for graph-colouring static relationships.
//!
//! The invariant is driven by Proptest over small, deliberately messy edge
//! declarations. It compares the direct implementation, its declared route,
//! and an independent scan of the graph's canonical edge list, so the test
//! does not merely compare two implementations that might share one bug.

#![allow(
    clippy::expect_used,
    reason = "law scaffolding fails loudly when bounded graph conversions are invalid"
)]

use constraint_solver_example_lns_graph_coloring::{Colour, Graph, GraphColouring};
use constraint_solver_lns::{Problem, RelatedVariables as _, VariableId};
use proptest::prelude::{Just, ProptestConfig, Strategy, prop_assert, prop_assert_eq, proptest};
use proptest::test_runner::TestCaseResult;

const MAX_ORDER: usize = 12;

/// Generates a bounded graph order and raw in-range endpoint pairs.
///
/// Reversed, duplicate, and self pairs are intentionally possible. The
/// harness removes self pairs before calling [`Graph::new`], whose public
/// contract rejects self-loops; the constructor then supplies the production
/// canonicalization of the remaining pairs (unordered, deduplicated, sorted).
fn raw_graphs() -> impl Strategy<Value = (usize, Vec<(usize, usize)>)> {
    (1_usize..=MAX_ORDER).prop_flat_map(|order| {
        (
            Just(order),
            proptest::collection::vec((0_usize..order, 0_usize..order), 0..=48),
        )
    })
}

/// Adapts generated raw declarations to the valid input accepted by
/// [`Graph::new`], while guaranteeing that orders with at least two vertices
/// exercise reversed and duplicate endpoint canonicalization on every case.
fn valid_edge_declarations(
    order: usize,
    mut raw_edges: Vec<(usize, usize)>,
) -> Vec<(usize, usize)> {
    if order > 1 {
        raw_edges.extend([(0, 1), (1, 0), (0, 1)]);
    }
    raw_edges.retain(|(left, right)| left != right);
    raw_edges
}

fn canonical_edge_oracle(raw_edges: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut canonical: Vec<(usize, usize)> = raw_edges
        .iter()
        .map(|(left, right)| {
            if left < right {
                (*left, *right)
            } else {
                (*right, *left)
            }
        })
        .collect();
    canonical.sort_unstable();
    canonical.dedup();
    canonical
}

fn bounded_colour(slot: usize) -> Colour {
    Colour::try_from(slot).expect("the generated graph fits the colour type")
}

fn bounded_variable(slot: usize) -> VariableId {
    VariableId(u32::try_from(slot).expect("the generated graph fits u32"))
}

/// Independently scans canonical edges to derive the expected binary
/// relationship stream for one vertex. This intentionally does not call
/// `Graph::neighbours`, the production accessor being tested indirectly.
fn edge_scan_oracle(
    order: usize,
    canonical_edges: &[(usize, usize)],
    variable: VariableId,
) -> Vec<(VariableId, u32)> {
    let Some(vertex) = variable.slot_within(order) else {
        return Vec::new();
    };
    let mut expected = Vec::new();
    for &(left, right) in canonical_edges {
        match (left == vertex, right == vertex) {
            (true, false) => expected.push((
                VariableId(u32::try_from(right).expect("the bounded graph fits u32")),
                2,
            )),
            (false, true) => expected.push((
                VariableId(u32::try_from(left).expect("the bounded graph fits u32")),
                2,
            )),
            (true, true) | (false, false) => {}
        }
    }
    expected
}

/// The law: for every generated graph and every valid or boundary variable,
/// direct and declared relationships equal an independent canonical-edge
/// oracle, and each route preserves the caller's existing output prefix.
///
/// The unique-colour state proves the relationship stream is static rather
/// than accidentally derived from conflicts: both evaluations must have zero
/// conflicts even when the oracle still reports edges. The loop includes all
/// valid vertices, the first invalid id, and `u32::MAX`, covering isolated,
/// high-degree, and unknown-variable cases in the same invariant.
fn related_variables_invariant(order: usize, raw_edges: Vec<(usize, usize)>) -> TestCaseResult {
    let declarations = valid_edge_declarations(order, raw_edges);
    let expected_edges = canonical_edge_oracle(&declarations);
    let graph = Graph::new(order, declarations);
    prop_assert_eq!(graph.edges(), expected_edges.as_slice());
    let problem = GraphColouring::new(graph, bounded_colour(order));
    let declared = problem.declared();
    let state: Vec<Colour> = (0..order).map(bounded_colour).collect();

    prop_assert!(problem.evaluate(&state).conflicts().is_empty());
    let (declared_evaluation, _) = Problem::evaluate_with_work(
        &declared,
        &state,
        constraint_solver_lns::EvaluationContext::Transaction,
    );
    prop_assert!(declared_evaluation.conflicts().is_empty());

    let first_invalid = bounded_variable(order);
    let variables = (0..order)
        .map(bounded_variable)
        .chain([first_invalid, VariableId(u32::MAX)]);
    let prefix = [(VariableId(u32::MAX), 77_u32)];

    for variable in variables {
        let oracle = edge_scan_oracle(order, &expected_edges, variable);
        let mut expected = prefix.to_vec();
        expected.extend_from_slice(&oracle);

        let mut direct = prefix.to_vec();
        problem.related(variable, &mut direct);
        let mut declared_related = prefix.to_vec();
        declared.related(variable, &mut declared_related);

        prop_assert_eq!(&direct, &expected);
        prop_assert_eq!(&declared_related, &expected);
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Drives the free-standing static-relationship invariant across graph
    /// orders, raw endpoint noise, and all variable-id boundary classes.
    #[test]
    fn canonical_graph_relationships_hold_for_generated_inputs(
        (order, raw_edges) in raw_graphs(),
    ) {
        related_variables_invariant(order, raw_edges)?;
    }
}
