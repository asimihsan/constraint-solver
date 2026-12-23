// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![expect(
    clippy::panic,
    unreachable_pub,
    reason = "shared integration-test support is imported by sibling test crates"
)]

use std::collections::BTreeMap;

use constraint_solver_core::{
    CandidateRef, CandidateSelectionAssignment, CpSolveStatus, EntityId, ModelBuilder, ModelIr,
};

#[path = "network_allocation/cache.rs"]
mod cache;
#[path = "exhaustive_indexes.rs"]
mod exhaustive_indexes;
#[path = "network_allocation/fixtures.rs"]
mod fixtures;

use cache::NetworkFixtureCache;
pub use fixtures::{fixtures, routing_wavelength_assignment};

const PROFIT_WEIGHT: i64 = 1_000;

#[derive(Clone, Debug)]
pub struct NetworkFixture {
    pub id: &'static str,
    pub family: NetworkFamily,
    pub edges: Vec<NetworkEdge>,
    pub demands: Vec<NetworkDemand>,
    pub expected_status: CpSolveStatus,
    pub expected_objective: Option<NetworkObjective>,
    pub expected_selection: Vec<(&'static str, &'static str)>,
    pub neighborhood_seeds: Vec<NetworkNeighborhoodSeed>,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum NetworkFamily {
    CircuitAllocationCandidatePaths,
    EdgeDisjointPaths,
    RoutingWavelengthAssignment,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct NetworkEdge {
    pub id: &'static str,
    pub endpoints: (&'static str, &'static str),
    pub capacity: i64,
    pub region: &'static str,
}

#[derive(Clone, Debug)]
pub struct NetworkDemand {
    pub id: &'static str,
    pub source: &'static str,
    pub target: &'static str,
    pub bandwidth: i64,
    pub profit: i64,
    pub required: bool,
    pub candidates: Vec<NetworkCandidate>,
}

#[derive(Clone, Debug)]
pub struct NetworkCandidate {
    pub id: &'static str,
    pub nodes: &'static [&'static str],
    pub path_cost: i64,
    pub wavelength: Option<&'static str>,
    pub reject: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NetworkNeighborhoodSeed {
    pub demands: Vec<&'static str>,
    pub detail: NetworkNeighborhoodDetail,
}

impl NetworkNeighborhoodSeed {
    pub const fn kind(&self) -> NetworkNeighborhoodKind {
        self.detail.kind()
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum NetworkNeighborhoodKind {
    CongestedEdge,
    GraphRegion,
    LongOrExpensivePaths,
    RejectedPlusOverlappingAccepted,
    Wavelength,
    RandomFiveToTwentyPercent,
    HeavyCandidatePathOverlap,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NetworkNeighborhoodDetail {
    CongestedEdge {
        edge: &'static str,
    },
    GraphRegion {
        region: &'static str,
    },
    PathCostAtLeast {
        path: &'static str,
        cost: i64,
    },
    RejectedDemandOverlap {
        rejected_demand: &'static str,
        overlapping_edge: &'static str,
    },
    Wavelength {
        wavelength: &'static str,
        edge: &'static str,
    },
    RandomDemandPercent {
        min_percent: u8,
        max_percent: u8,
        minimum_count: usize,
    },
    CandidatePathOverlap {
        edge: &'static str,
        candidate_count: usize,
    },
}

impl NetworkNeighborhoodDetail {
    pub const fn kind(&self) -> NetworkNeighborhoodKind {
        match self {
            Self::CongestedEdge { .. } => NetworkNeighborhoodKind::CongestedEdge,
            Self::GraphRegion { .. } => NetworkNeighborhoodKind::GraphRegion,
            Self::PathCostAtLeast { .. } => NetworkNeighborhoodKind::LongOrExpensivePaths,
            Self::RejectedDemandOverlap { .. } => {
                NetworkNeighborhoodKind::RejectedPlusOverlappingAccepted
            }
            Self::Wavelength { .. } => NetworkNeighborhoodKind::Wavelength,
            Self::RandomDemandPercent { .. } => NetworkNeighborhoodKind::RandomFiveToTwentyPercent,
            Self::CandidatePathOverlap { .. } => NetworkNeighborhoodKind::HeavyCandidatePathOverlap,
        }
    }
}

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct NetworkObjective {
    pub accepted_count: usize,
    pub profit: i64,
    pub path_cost: i64,
    pub encoded_score: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NetworkCheckReport {
    pub objective: NetworkObjective,
    pub failures: Vec<NetworkCheckFailure>,
}

impl NetworkCheckReport {
    pub const fn valid(&self) -> bool {
        self.failures.is_empty()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NetworkCheckFailure {
    pub kind: NetworkCheckFailureKind,
    pub demand: Option<&'static str>,
    pub path: Option<String>,
    pub edge: Option<String>,
    pub wavelength: Option<String>,
    pub detail: String,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum NetworkCheckFailureKind {
    MissingSelection,
    UnknownCandidate,
    RejectedRequiredDemand,
    RejectedCandidateCarriesPathEvidence,
    PathEndpointMismatch,
    MissingEdge,
    CapacityExceeded,
    WavelengthReuse,
    ObjectiveMismatch,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NetworkOracleReport {
    pub status: CpSolveStatus,
    pub objective: Option<NetworkObjective>,
    pub feasible_count: u64,
    pub assignments_visited: u64,
}

impl NetworkFixture {
    pub fn build_model(&self) -> ModelIr {
        let cache = NetworkFixtureCache::new(self);
        let mut builder = ModelBuilder::new(format!("corpus-network-allocation/{}", self.id));
        for demand in &self.demands {
            builder
                .add_choice_item(
                    demand.id,
                    demand.candidates.iter().map(|candidate| candidate.id),
                )
                .add_exact_one(demand.id);
            for candidate in &demand.candidates {
                builder.add_candidate_cost(
                    candidate_ref(demand.id, candidate.id),
                    format!("network:{}:{}:{}", self.id, demand.id, candidate.id),
                    1,
                    encoded_cost(demand, candidate),
                    format!("{} chooses {}", demand.id, candidate.id),
                );
            }
        }
        self.add_conflicts(&mut builder, &cache);
        let Ok(model) = builder.finish() else {
            panic!("network-allocation fixture should build through public ModelBuilder");
        };
        model
    }

    #[expect(
        clippy::too_many_lines,
        reason = "independent test checker keeps validation order explicit"
    )]
    pub fn check_assignment(
        &self,
        assignment: &CandidateSelectionAssignment,
        expected: Option<NetworkObjective>,
    ) -> NetworkCheckReport {
        let mut objective = NetworkObjective::default();
        let mut failures = Vec::new();
        let mut edge_loads = BTreeMap::<&'static str, i64>::new();
        let mut edge_wavelengths = BTreeMap::<(&'static str, &'static str), &'static str>::new();

        for demand in &self.demands {
            let Some(candidate_id) = assignment.get(demand.id) else {
                failures.push(failure(
                    NetworkCheckFailureKind::MissingSelection,
                    demand.id,
                    None,
                    None,
                    None,
                    "demand has no selected candidate",
                ));
                continue;
            };
            let Some(candidate) = demand.candidate(candidate_id) else {
                failures.push(failure(
                    NetworkCheckFailureKind::UnknownCandidate,
                    demand.id,
                    Some(candidate_id.as_str()),
                    None,
                    None,
                    "selected candidate is not declared for demand",
                ));
                continue;
            };
            if candidate.reject {
                if !candidate.nodes.is_empty()
                    || candidate.wavelength.is_some()
                    || candidate.path_cost != 0
                {
                    failures.push(failure(
                        NetworkCheckFailureKind::RejectedCandidateCarriesPathEvidence,
                        demand.id,
                        Some(candidate.id),
                        None,
                        candidate.wavelength,
                        "reject candidate must not carry path, wavelength, or path cost evidence",
                    ));
                }
                if demand.required {
                    failures.push(failure(
                        NetworkCheckFailureKind::RejectedRequiredDemand,
                        demand.id,
                        Some(candidate.id),
                        None,
                        None,
                        "required demand selected a reject candidate",
                    ));
                }
                continue;
            }
            objective.accepted_count += 1;
            objective.profit += demand.profit;
            objective.path_cost += candidate.path_cost;
            objective.encoded_score += encoded_cost(demand, candidate);
            if candidate.nodes.first() != Some(&demand.source)
                || candidate.nodes.last() != Some(&demand.target)
            {
                failures.push(failure(
                    NetworkCheckFailureKind::PathEndpointMismatch,
                    demand.id,
                    Some(candidate.id),
                    None,
                    None,
                    "candidate path endpoints do not match demand source and target",
                ));
            }
            for endpoints in candidate.nodes.windows(2) {
                let [left, right] = endpoints else {
                    continue;
                };
                let Some(edge) = self.find_edge(left, right) else {
                    failures.push(failure(
                        NetworkCheckFailureKind::MissingEdge,
                        demand.id,
                        Some(candidate.id),
                        None,
                        None,
                        format!("no graph edge connects {left} to {right}"),
                    ));
                    continue;
                };
                *edge_loads.entry(edge.id).or_default() += demand.bandwidth;
                if let Some(wavelength) = candidate.wavelength
                    && let Some(first_path) =
                        edge_wavelengths.insert((edge.id, wavelength), candidate.id)
                {
                    failures.push(failure(
                        NetworkCheckFailureKind::WavelengthReuse,
                        demand.id,
                        Some(candidate.id),
                        Some(edge.id),
                        Some(wavelength),
                        format!("edge-wavelength pair already used by candidate {first_path}"),
                    ));
                }
            }
        }
        for edge in &self.edges {
            let load = edge_loads.get(edge.id).copied().unwrap_or_default();
            if load > edge.capacity {
                failures.push(failure(
                    NetworkCheckFailureKind::CapacityExceeded,
                    "",
                    None,
                    Some(edge.id),
                    None,
                    format!("edge load {load} exceeds capacity {}", edge.capacity),
                ));
            }
        }
        if let Some(expected_objective) = expected
            && objective != expected_objective
        {
            failures.push(failure(
                NetworkCheckFailureKind::ObjectiveMismatch,
                "",
                None,
                None,
                None,
                format!("objective {objective:?} did not match {expected_objective:?}"),
            ));
        }
        NetworkCheckReport {
            objective,
            failures,
        }
    }

    pub fn oracle(&self) -> NetworkOracleReport {
        NetworkFixtureCache::new(self).oracle(self)
    }

    fn add_conflicts(&self, builder: &mut ModelBuilder, cache: &NetworkFixtureCache) {
        for left_index in 0..self.demands.len() {
            for right_index in (left_index + 1)..self.demands.len() {
                self.add_conflicts_between(
                    builder,
                    cache,
                    &self.demands[left_index],
                    &self.demands[right_index],
                );
            }
        }
    }

    fn add_conflicts_between(
        &self,
        builder: &mut ModelBuilder,
        cache: &NetworkFixtureCache,
        left: &NetworkDemand,
        right: &NetworkDemand,
    ) {
        for left_candidate in &left.candidates {
            for right_candidate in &right.candidates {
                if cache.candidates_conflict(self, left, left_candidate, right, right_candidate) {
                    builder.add_forbidden_pair(
                        candidate_ref(left.id, left_candidate.id),
                        candidate_ref(right.id, right_candidate.id),
                    );
                }
            }
        }
    }

    fn find_edge(&self, left: &str, right: &str) -> Option<&NetworkEdge> {
        self.edges.iter().find(|edge| {
            (edge.endpoints.0 == left && edge.endpoints.1 == right)
                || (edge.endpoints.0 == right && edge.endpoints.1 == left)
        })
    }
}

impl NetworkDemand {
    fn candidate(&self, id: &EntityId) -> Option<&NetworkCandidate> {
        self.candidates
            .iter()
            .find(|candidate| candidate.id == id.as_str())
    }
}

pub fn candidate_ref(demand: &'static str, candidate: &'static str) -> CandidateRef {
    CandidateRef::new(demand, candidate)
}

pub const fn encoded_cost(demand: &NetworkDemand, candidate: &NetworkCandidate) -> i64 {
    if candidate.reject {
        0
    } else {
        candidate.path_cost - demand.profit * PROFIT_WEIGHT
    }
}

fn failure(
    kind: NetworkCheckFailureKind,
    demand: &'static str,
    path: Option<&str>,
    edge: Option<&str>,
    wavelength: Option<&str>,
    detail: impl Into<String>,
) -> NetworkCheckFailure {
    NetworkCheckFailure {
        kind,
        demand: (!demand.is_empty()).then_some(demand),
        path: path.map(ToOwned::to_owned),
        edge: edge.map(ToOwned::to_owned),
        wavelength: wavelength.map(ToOwned::to_owned),
        detail: detail.into(),
    }
}
