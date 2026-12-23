// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![expect(
    clippy::missing_const_for_fn,
    unreachable_pub,
    reason = "fixture constructor helpers use one uniform style for integration tests"
)]

use super::{
    NetworkCandidate, NetworkDemand, NetworkEdge, NetworkFamily, NetworkFixture,
    NetworkNeighborhoodDetail, NetworkNeighborhoodSeed, NetworkObjective,
};

pub fn fixtures() -> Vec<NetworkFixture> {
    vec![
        circuit_allocation_candidate_paths(),
        edge_disjoint_paths_feasible(),
        edge_disjoint_paths_required_infeasible(),
        routing_wavelength_assignment(),
    ]
}

pub fn routing_wavelength_assignment() -> NetworkFixture {
    NetworkFixture {
        id: "routing_wavelength_assignment/two-demands-two-wavelengths",
        family: NetworkFamily::RoutingWavelengthAssignment,
        edges: vec![
            edge("a-b", "a", "b", 2, "upper"),
            edge("b-c", "b", "c", 2, "upper"),
        ],
        demands: vec![
            demand(
                "r1",
                "a",
                "c",
                5,
                false,
                vec![
                    wpath("00-upper-w0", &["a", "b", "c"], 2, "w0"),
                    wpath("01-upper-w1", &["a", "b", "c"], 3, "w1"),
                    reject(),
                ],
            ),
            demand(
                "r2",
                "a",
                "c",
                5,
                false,
                vec![
                    wpath("00-upper-w0", &["a", "b", "c"], 2, "w0"),
                    wpath("01-upper-w1", &["a", "b", "c"], 2, "w1"),
                    reject(),
                ],
            ),
        ],
        expected_status: constraint_solver_core::CpSolveStatus::Optimal,
        expected_objective: Some(NetworkObjective {
            accepted_count: 2,
            profit: 10,
            path_cost: 4,
            encoded_score: -9_996,
        }),
        expected_selection: vec![("r1", "00-upper-w0"), ("r2", "01-upper-w1")],
        neighborhood_seeds: vec![seed(
            vec!["r1", "r2"],
            NetworkNeighborhoodDetail::Wavelength {
                wavelength: "w0",
                edge: "a-b",
            },
        )],
    }
}

fn circuit_allocation_candidate_paths() -> NetworkFixture {
    NetworkFixture {
        id: "circuit_allocation_candidate_paths/tiny-profit-cost",
        family: NetworkFamily::CircuitAllocationCandidatePaths,
        edges: vec![
            edge("a-b", "a", "b", 1, "north"),
            edge("b-c", "b", "c", 1, "north"),
            edge("a-d", "a", "d", 1, "south"),
            edge("d-c", "d", "c", 1, "south"),
            edge("b-d", "b", "d", 1, "core"),
        ],
        demands: vec![
            demand(
                "d1",
                "a",
                "c",
                10,
                false,
                vec![
                    path("00-east", &["a", "b", "c"], 2),
                    path("01-west", &["a", "d", "c"], 4),
                    reject(),
                ],
            ),
            demand(
                "d2",
                "a",
                "c",
                8,
                false,
                vec![path("00-east", &["a", "b", "c"], 2), reject()],
            ),
            demand(
                "d3",
                "b",
                "d",
                3,
                false,
                vec![path("00-direct", &["b", "d"], 1), reject()],
            ),
        ],
        expected_status: constraint_solver_core::CpSolveStatus::Optimal,
        expected_objective: Some(NetworkObjective {
            accepted_count: 3,
            profit: 21,
            path_cost: 7,
            encoded_score: -20_993,
        }),
        expected_selection: vec![("d1", "01-west"), ("d2", "00-east"), ("d3", "00-direct")],
        neighborhood_seeds: vec![
            seed(
                vec!["d1", "d2"],
                NetworkNeighborhoodDetail::CongestedEdge { edge: "a-b" },
            ),
            seed(
                vec!["d1", "d3"],
                NetworkNeighborhoodDetail::GraphRegion { region: "south" },
            ),
            seed(
                vec!["d1"],
                NetworkNeighborhoodDetail::PathCostAtLeast {
                    path: "01-west",
                    cost: 4,
                },
            ),
            seed(
                vec!["d1", "d2"],
                NetworkNeighborhoodDetail::RejectedDemandOverlap {
                    rejected_demand: "d2",
                    overlapping_edge: "a-b",
                },
            ),
            seed(
                vec!["d1", "d2"],
                NetworkNeighborhoodDetail::CandidatePathOverlap {
                    edge: "a-b",
                    candidate_count: 2,
                },
            ),
        ],
    }
}

fn edge_disjoint_paths_feasible() -> NetworkFixture {
    NetworkFixture {
        id: "edge_disjoint_paths/two-demands-two-paths",
        family: NetworkFamily::EdgeDisjointPaths,
        edges: disjoint_edges(),
        demands: vec![
            demand(
                "e1",
                "s",
                "t",
                1,
                true,
                vec![
                    path("00-upper", &["s", "u", "t"], 2),
                    path("01-lower", &["s", "l", "t"], 3),
                ],
            ),
            demand(
                "e2",
                "s",
                "t",
                1,
                true,
                vec![
                    path("00-upper", &["s", "u", "t"], 3),
                    path("01-lower", &["s", "l", "t"], 2),
                ],
            ),
        ],
        expected_status: constraint_solver_core::CpSolveStatus::Optimal,
        expected_objective: Some(NetworkObjective {
            accepted_count: 2,
            profit: 2,
            path_cost: 4,
            encoded_score: -1_996,
        }),
        expected_selection: vec![("e1", "00-upper"), ("e2", "01-lower")],
        neighborhood_seeds: vec![seed(
            vec!["e1"],
            NetworkNeighborhoodDetail::RandomDemandPercent {
                min_percent: 5,
                max_percent: 20,
                minimum_count: 1,
            },
        )],
    }
}

fn edge_disjoint_paths_required_infeasible() -> NetworkFixture {
    NetworkFixture {
        id: "edge_disjoint_paths/required-pigeonhole-unsat",
        family: NetworkFamily::EdgeDisjointPaths,
        edges: disjoint_edges(),
        demands: vec![
            demand(
                "u1",
                "s",
                "t",
                1,
                true,
                vec![
                    path("00-upper", &["s", "u", "t"], 2),
                    path("01-lower", &["s", "l", "t"], 2),
                ],
            ),
            demand(
                "u2",
                "s",
                "t",
                1,
                true,
                vec![
                    path("00-upper", &["s", "u", "t"], 2),
                    path("01-lower", &["s", "l", "t"], 2),
                ],
            ),
            demand(
                "u3",
                "s",
                "t",
                1,
                true,
                vec![
                    path("00-upper", &["s", "u", "t"], 2),
                    path("01-lower", &["s", "l", "t"], 2),
                ],
            ),
        ],
        expected_status: constraint_solver_core::CpSolveStatus::Infeasible,
        expected_objective: None,
        expected_selection: Vec::new(),
        neighborhood_seeds: Vec::new(),
    }
}

fn edge(
    id: &'static str,
    left: &'static str,
    right: &'static str,
    capacity: i64,
    region: &'static str,
) -> NetworkEdge {
    NetworkEdge {
        id,
        endpoints: (left, right),
        capacity,
        region,
    }
}

fn disjoint_edges() -> Vec<NetworkEdge> {
    vec![
        edge("s-u", "s", "u", 1, "upper"),
        edge("u-t", "u", "t", 1, "upper"),
        edge("s-l", "s", "l", 1, "lower"),
        edge("l-t", "l", "t", 1, "lower"),
    ]
}

fn demand(
    id: &'static str,
    source: &'static str,
    target: &'static str,
    profit: i64,
    required: bool,
    candidates: Vec<NetworkCandidate>,
) -> NetworkDemand {
    NetworkDemand {
        id,
        source,
        target,
        bandwidth: 1,
        profit,
        required,
        candidates,
    }
}

fn path(id: &'static str, nodes: &'static [&'static str], path_cost: i64) -> NetworkCandidate {
    NetworkCandidate {
        id,
        nodes,
        path_cost,
        wavelength: None,
        reject: false,
    }
}

fn wpath(
    id: &'static str,
    nodes: &'static [&'static str],
    path_cost: i64,
    wavelength: &'static str,
) -> NetworkCandidate {
    NetworkCandidate {
        id,
        nodes,
        path_cost,
        wavelength: Some(wavelength),
        reject: false,
    }
}

fn reject() -> NetworkCandidate {
    NetworkCandidate {
        id: "99-reject",
        nodes: &[],
        path_cost: 0,
        wavelength: None,
        reject: true,
    }
}

fn seed(demands: Vec<&'static str>, detail: NetworkNeighborhoodDetail) -> NetworkNeighborhoodSeed {
    NetworkNeighborhoodSeed { demands, detail }
}
