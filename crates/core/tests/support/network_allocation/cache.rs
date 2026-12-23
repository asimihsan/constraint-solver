// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![expect(
    unreachable_pub,
    reason = "shared integration-test support is imported by its parent module"
)]

use std::collections::BTreeMap;

use constraint_solver_core::CpSolveStatus;

use super::{
    NetworkCandidate, NetworkDemand, NetworkFixture, NetworkObjective, NetworkOracleReport,
    encoded_cost, exhaustive_indexes::ExhaustiveIndexAssignments,
};

const EMPTY_EDGES: &[usize] = &[];

pub struct NetworkFixtureCache {
    candidate_edges: BTreeMap<(&'static str, &'static str), Vec<usize>>,
}

struct NetworkObjectiveScratch {
    loads: Vec<i64>,
    edge_wavelengths: Vec<(usize, &'static str)>,
}

impl NetworkObjectiveScratch {
    fn new(edge_count: usize) -> Self {
        Self {
            loads: vec![0; edge_count],
            edge_wavelengths: Vec::new(),
        }
    }

    fn clear(&mut self) {
        self.loads.fill(0);
        self.edge_wavelengths.clear();
    }
}

impl NetworkFixtureCache {
    pub fn new(fixture: &NetworkFixture) -> Self {
        let mut candidate_edges = BTreeMap::new();
        for demand in &fixture.demands {
            for candidate in &demand.candidates {
                candidate_edges.insert(
                    (demand.id, candidate.id),
                    path_edge_indexes(fixture, candidate),
                );
            }
        }
        Self { candidate_edges }
    }

    pub fn candidates_conflict(
        &self,
        fixture: &NetworkFixture,
        left_demand: &NetworkDemand,
        left_candidate: &NetworkCandidate,
        right_demand: &NetworkDemand,
        right_candidate: &NetworkCandidate,
    ) -> bool {
        if left_candidate.reject || right_candidate.reject {
            return false;
        }
        let left_edges = self.candidate_edges(left_demand, left_candidate);
        let right_edges = self.candidate_edges(right_demand, right_candidate);
        capacity_exceeded_for_pair(
            fixture,
            left_edges,
            left_demand.bandwidth,
            right_edges,
            right_demand.bandwidth,
        ) || left_candidate.wavelength.is_some()
            && left_candidate.wavelength == right_candidate.wavelength
            && left_edges.iter().any(|edge| right_edges.contains(edge))
    }

    pub fn oracle(&self, fixture: &NetworkFixture) -> NetworkOracleReport {
        let cardinalities = fixture
            .demands
            .iter()
            .map(|demand| demand.candidates.len())
            .collect();
        let mut assignments = ExhaustiveIndexAssignments::new(cardinalities);
        let mut feasible_count = 0;
        let mut assignments_visited = 0;
        let mut best = None;
        let mut scratch = NetworkObjectiveScratch::new(fixture.edges.len());
        while let Some(indexes) = assignments.next() {
            assignments_visited += 1;
            if let Some(objective) = self.objective_for_indexes(fixture, indexes, &mut scratch) {
                feasible_count += 1;
                if best.as_ref().is_none_or(|current: &NetworkObjective| {
                    objective.encoded_score < current.encoded_score
                }) {
                    best = Some(objective);
                }
            }
        }
        NetworkOracleReport {
            status: if best.is_some() {
                CpSolveStatus::Optimal
            } else {
                CpSolveStatus::Infeasible
            },
            objective: best,
            feasible_count,
            assignments_visited,
        }
    }

    fn candidate_edges(&self, demand: &NetworkDemand, candidate: &NetworkCandidate) -> &[usize] {
        self.candidate_edges
            .get(&(demand.id, candidate.id))
            .map_or(EMPTY_EDGES, Vec::as_slice)
    }

    fn objective_for_indexes(
        &self,
        fixture: &NetworkFixture,
        indexes: &[usize],
        scratch: &mut NetworkObjectiveScratch,
    ) -> Option<NetworkObjective> {
        let mut objective = NetworkObjective::default();
        scratch.clear();
        for (demand, index) in fixture.demands.iter().zip(indexes.iter().copied()) {
            let candidate = &demand.candidates[index];
            if candidate.reject {
                if demand.required {
                    return None;
                }
                continue;
            }
            let edges = self.candidate_edges(demand, candidate);
            if edges.len() != candidate.nodes.len().saturating_sub(1) {
                return None;
            }
            objective.accepted_count += 1;
            objective.profit += demand.profit;
            objective.path_cost += candidate.path_cost;
            objective.encoded_score += encoded_cost(demand, candidate);
            for edge in edges {
                scratch.loads[*edge] += demand.bandwidth;
                if let Some(wavelength) = candidate.wavelength {
                    let edge_wavelength = (*edge, wavelength);
                    if scratch.edge_wavelengths.contains(&edge_wavelength) {
                        return None;
                    }
                    scratch.edge_wavelengths.push(edge_wavelength);
                }
            }
        }
        scratch
            .loads
            .iter()
            .enumerate()
            .all(|(index, load)| *load <= fixture.edges[index].capacity)
            .then_some(objective)
    }
}

fn path_edge_indexes(fixture: &NetworkFixture, candidate: &NetworkCandidate) -> Vec<usize> {
    candidate
        .nodes
        .windows(2)
        .filter_map(|endpoints| {
            let [left, right] = endpoints else {
                return None;
            };
            fixture.edges.iter().position(|edge| {
                (edge.endpoints.0 == *left && edge.endpoints.1 == *right)
                    || (edge.endpoints.0 == *right && edge.endpoints.1 == *left)
            })
        })
        .collect()
}

fn capacity_exceeded_for_pair(
    fixture: &NetworkFixture,
    left_edges: &[usize],
    left_bandwidth: i64,
    right_edges: &[usize],
    right_bandwidth: i64,
) -> bool {
    left_edges
        .iter()
        .chain(right_edges.iter())
        .copied()
        .any(|edge| {
            edge_load(left_edges, edge, left_bandwidth)
                + edge_load(right_edges, edge, right_bandwidth)
                > fixture.edges[edge].capacity
        })
}

fn edge_load(edges: &[usize], edge: usize, bandwidth: i64) -> i64 {
    let mut load = 0;
    for candidate_edge in edges {
        if *candidate_edge == edge {
            load += bandwidth;
        }
    }
    load
}
