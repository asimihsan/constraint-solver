// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Network-allocation quick benchmark cases.

mod runner;

use super::{BenchmarkCaseOutcome, BenchmarkError};
use runner::run_network_case;

pub(crate) fn circuit_allocation_candidate_paths() -> Result<BenchmarkCaseOutcome, BenchmarkError> {
    run_network_case(NetworkCase {
        id: "circuit_allocation_candidate_paths/tiny-profit-cost",
        edges: vec![
            edge("a-b", "a", "b", 1),
            edge("b-c", "b", "c", 1),
            edge("a-d", "a", "d", 1),
            edge("d-c", "d", "c", 1),
            edge("b-d", "b", "d", 1),
        ],
        demands: vec![
            optional_demand(
                "d1",
                "a",
                "c",
                1,
                10,
                vec![
                    path("00-east", vec!["a", "b", "c"], 2),
                    path("01-west", vec!["a", "d", "c"], 4),
                    reject(),
                ],
            ),
            optional_demand(
                "d2",
                "a",
                "c",
                1,
                8,
                vec![path("00-east", vec!["a", "b", "c"], 2), reject()],
            ),
            optional_demand(
                "d3",
                "b",
                "d",
                1,
                3,
                vec![path("00-direct", vec!["b", "d"], 1), reject()],
            ),
        ],
        expected: Some(NetworkObjective {
            accepted_count: 3,
            profit: 21,
            path_cost: 7,
            encoded_score: -20_993,
        }),
        assignment_limit: 18,
    })
}

pub(crate) fn edge_disjoint_paths() -> Result<BenchmarkCaseOutcome, BenchmarkError> {
    run_network_case(NetworkCase {
        id: "edge_disjoint_paths/two-demands-two-paths",
        edges: disjoint_edges(),
        demands: vec![
            required_demand(
                "e1",
                "s",
                "t",
                1,
                1,
                vec![
                    path("00-upper", vec!["s", "u", "t"], 2),
                    path("01-lower", vec!["s", "l", "t"], 3),
                ],
            ),
            required_demand(
                "e2",
                "s",
                "t",
                1,
                1,
                vec![
                    path("00-upper", vec!["s", "u", "t"], 3),
                    path("01-lower", vec!["s", "l", "t"], 2),
                ],
            ),
        ],
        expected: Some(NetworkObjective {
            accepted_count: 2,
            profit: 2,
            path_cost: 4,
            encoded_score: -1_996,
        }),
        assignment_limit: 4,
    })
}

pub(crate) fn routing_wavelength_assignment() -> Result<BenchmarkCaseOutcome, BenchmarkError> {
    run_network_case(NetworkCase {
        id: "routing_wavelength_assignment/two-demands-two-wavelengths",
        edges: vec![edge("a-b", "a", "b", 2), edge("b-c", "b", "c", 2)],
        demands: vec![
            optional_demand(
                "r1",
                "a",
                "c",
                1,
                5,
                vec![
                    wpath("00-upper-w0", vec!["a", "b", "c"], 2, "w0"),
                    wpath("01-upper-w1", vec!["a", "b", "c"], 3, "w1"),
                    reject(),
                ],
            ),
            optional_demand(
                "r2",
                "a",
                "c",
                1,
                5,
                vec![
                    wpath("00-upper-w0", vec!["a", "b", "c"], 2, "w0"),
                    wpath("01-upper-w1", vec!["a", "b", "c"], 2, "w1"),
                    reject(),
                ],
            ),
        ],
        expected: Some(NetworkObjective {
            accepted_count: 2,
            profit: 10,
            path_cost: 4,
            encoded_score: -9_996,
        }),
        assignment_limit: 9,
    })
}

#[derive(Clone, Debug)]
struct NetworkCase {
    id: &'static str,
    edges: Vec<Edge>,
    demands: Vec<Demand>,
    expected: Option<NetworkObjective>,
    assignment_limit: u64,
}

#[derive(Clone, Debug)]
struct Edge {
    id: &'static str,
    endpoints: (&'static str, &'static str),
    capacity: i64,
}

#[derive(Clone, Debug)]
struct Demand {
    id: &'static str,
    source: &'static str,
    target: &'static str,
    bandwidth: i64,
    profit: i64,
    required: bool,
    candidates: Vec<PathCandidate>,
}

#[derive(Clone, Copy, Debug)]
struct DemandProfile {
    id: &'static str,
    source: &'static str,
    target: &'static str,
    bandwidth: i64,
    profit: i64,
    required: bool,
}

#[derive(Clone, Debug)]
struct PathCandidate {
    id: &'static str,
    nodes: Vec<&'static str>,
    path_cost: i64,
    wavelength: Option<&'static str>,
    reject: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct NetworkObjective {
    accepted_count: usize,
    profit: i64,
    path_cost: i64,
    encoded_score: i64,
}

fn disjoint_edges() -> Vec<Edge> {
    vec![
        edge("s-u", "s", "u", 1),
        edge("u-t", "u", "t", 1),
        edge("s-l", "s", "l", 1),
        edge("l-t", "l", "t", 1),
    ]
}

const fn edge(id: &'static str, left: &'static str, right: &'static str, capacity: i64) -> Edge {
    Edge {
        id,
        endpoints: (left, right),
        capacity,
    }
}

const fn optional_demand(
    id: &'static str,
    source: &'static str,
    target: &'static str,
    bandwidth: i64,
    profit: i64,
    candidates: Vec<PathCandidate>,
) -> Demand {
    demand(
        profile(id, source, target, bandwidth, profit, false),
        candidates,
    )
}

const fn required_demand(
    id: &'static str,
    source: &'static str,
    target: &'static str,
    bandwidth: i64,
    profit: i64,
    candidates: Vec<PathCandidate>,
) -> Demand {
    demand(
        profile(id, source, target, bandwidth, profit, true),
        candidates,
    )
}

const fn demand(profile: DemandProfile, candidates: Vec<PathCandidate>) -> Demand {
    Demand {
        id: profile.id,
        source: profile.source,
        target: profile.target,
        bandwidth: profile.bandwidth,
        profit: profile.profit,
        required: profile.required,
        candidates,
    }
}

const fn profile(
    id: &'static str,
    source: &'static str,
    target: &'static str,
    bandwidth: i64,
    profit: i64,
    required: bool,
) -> DemandProfile {
    DemandProfile {
        id,
        source,
        target,
        bandwidth,
        profit,
        required,
    }
}

const fn path(id: &'static str, nodes: Vec<&'static str>, path_cost: i64) -> PathCandidate {
    PathCandidate {
        id,
        nodes,
        path_cost,
        wavelength: None,
        reject: false,
    }
}

const fn wpath(
    id: &'static str,
    nodes: Vec<&'static str>,
    path_cost: i64,
    wavelength: &'static str,
) -> PathCandidate {
    PathCandidate {
        id,
        nodes,
        path_cost,
        wavelength: Some(wavelength),
        reject: false,
    }
}

const fn reject() -> PathCandidate {
    PathCandidate {
        id: "reject",
        nodes: Vec::new(),
        path_cost: 0,
        wavelength: None,
        reject: true,
    }
}
