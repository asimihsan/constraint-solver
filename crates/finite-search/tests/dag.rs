// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent closure oracle for the bounded DAG.

use constraint_solver_finite_search::dag::{DagError, DagInsertion, SmallDag};
use proptest::prelude::*;

fn closure(mut edges: Vec<Vec<bool>>) -> Vec<Vec<bool>> {
    for via in 0..edges.len() {
        for source in 0..edges.len() {
            for target in 0..edges.len() {
                edges[source][target] |= edges[source][via] && edges[via][target];
            }
        }
    }
    edges
}

proptest! {
    #[test]
    fn edge_insertion_matches_floyd_warshall(
        (count, edges) in (1_usize..=8).prop_flat_map(|count| {
            (Just(count), prop::collection::vec((0..count, 0..count), 0..40))
        }),
    ) {
        let mut graph = SmallDag::new(count).unwrap();
        let mut adjacency = vec![vec![false; count]; count];
        for (from, to) in edges {
            let mut candidate = adjacency.clone();
            candidate[from][to] = true;
            let reached = closure(candidate.clone());
            let status = graph.try_add_edge(from, to).unwrap();
            if (0..count).any(|vertex| reached[vertex][vertex]) {
                prop_assert_eq!(status, DagInsertion::WouldCycle);
            } else {
                prop_assert_eq!(status, DagInsertion::Accepted);
                adjacency = candidate;
            }
            for (source, row) in closure(adjacency.clone()).iter().enumerate() {
                for (target, &expected) in row.iter().enumerate() {
                    prop_assert_eq!(graph.reaches(source, target), Ok(expected));
                }
            }
        }
    }
}

#[test]
fn validates_bounds_and_can_reuse_a_cleared_graph() {
    assert_eq!(
        SmallDag::new(65),
        Err(DagError::TooManyVertices { count: 65 })
    );
    assert_eq!(
        SmallDag::new(0).unwrap().try_add_edge(0, 0),
        Err(DagError::VertexOutOfBounds {
            vertex: 0,
            count: 0
        })
    );
    let mut graph = SmallDag::new(64).unwrap();
    assert_eq!(graph.try_add_edge(0, 63), Ok(DagInsertion::Accepted));
    assert_eq!(graph.try_add_edge(63, 0), Ok(DagInsertion::WouldCycle));
    assert_eq!(graph.reaches(0, 63), Ok(true));
    assert_eq!(graph.reaches(63, 0), Ok(false));
    assert_eq!(
        graph.reaches(0, 64),
        Err(DagError::VertexOutOfBounds {
            vertex: 64,
            count: 64
        })
    );
    graph.clear();
    assert_eq!(graph.reaches(0, 63), Ok(false));
    assert_eq!(graph.try_add_edge(63, 0), Ok(DagInsertion::Accepted));
}
