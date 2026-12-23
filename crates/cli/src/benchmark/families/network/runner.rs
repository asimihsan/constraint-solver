// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Network-allocation benchmark execution and checking.

use std::collections::BTreeMap;

use constraint_solver_core::{
    CandidateRef, CandidateSelectionAssignment, CheckerStatus, CpSolveBudget, CpSolveStatus,
    EntityId, ModelBuilder, ModelIr, SmallCandidateSelectionBackend, SolveAssignment,
    SolveBackendReport, SolveRequest, check_candidate_selection_assignment,
};

use super::{Demand, Edge, NetworkCase, NetworkObjective, PathCandidate};
use crate::benchmark::families::{
    BenchmarkCaseOutcome, BenchmarkError, expected_status_from_cp, proof_status_from_cp,
};

const PROFIT_WEIGHT: i64 = 1_000;

pub(super) fn run_network_case(case: NetworkCase) -> Result<BenchmarkCaseOutcome, BenchmarkError> {
    let model = build_model(&case)?;
    let lowering = model
        .lower_to_candidate_selection_problem()
        .map_err(|error| {
            BenchmarkError::Execution(format!("{} failed lowering: {error:?}", case.id))
        })?;
    let report = SolveRequest::candidate_selection(&model, &SmallCandidateSelectionBackend)
        .with_budget(CpSolveBudget::assignment_limit(case.assignment_limit))
        .solve();
    let checker_status = match (&report.status, &report.assignment) {
        (
            CpSolveStatus::Optimal | CpSolveStatus::Feasible,
            Some(SolveAssignment::CandidateSelection(assignment)),
        ) => {
            let generic_check =
                check_candidate_selection_assignment(&lowering.problem, assignment, case.id);
            let network_failures = check_network_assignment(&case, assignment);
            CheckerStatus::from_failure_count(
                generic_check
                    .failures
                    .len()
                    .saturating_add(network_failures),
            )
        }
        (CpSolveStatus::Infeasible, None) => CheckerStatus::Valid,
        _other => CheckerStatus::Invalid { failure_count: 1 },
    };
    let backend_report = match report.backend_report.as_ref() {
        Some(SolveBackendReport::CandidateSelection(candidate_report)) => Some(candidate_report),
        Some(SolveBackendReport::ExactCp(_)) => {
            return Err(BenchmarkError::Execution(format!(
                "{} solved through the wrong backend target",
                case.id
            )));
        }
        None => None,
    };
    Ok(BenchmarkCaseOutcome::checked(
        expected_status_from_cp(&report.status),
        backend_report
            .and_then(|network_report| network_report.score())
            .and_then(super::super::objective_value),
        proof_status_from_cp(&report.status),
        checker_status,
    ))
}

fn build_model(case: &NetworkCase) -> Result<ModelIr, BenchmarkError> {
    validate_paths(case)?;
    let mut builder = ModelBuilder::new(format!("quick-network/{}", case.id));
    for demand in &case.demands {
        builder
            .add_choice_item(
                demand.id,
                demand.candidates.iter().map(|candidate| candidate.id),
            )
            .add_exact_one(demand.id);
        for candidate in &demand.candidates {
            builder.add_candidate_cost(
                candidate_ref(demand.id, candidate.id),
                format!("network:{}:{}:{}", case.id, demand.id, candidate.id),
                1,
                encoded_cost(demand, candidate),
                format!("{} chooses {}", demand.id, candidate.id),
            );
        }
    }
    for (left_demand, left_candidate, right_demand, right_candidate) in conflicts(case) {
        builder.add_forbidden_pair(
            candidate_ref(left_demand, left_candidate),
            candidate_ref(right_demand, right_candidate),
        );
    }
    builder.finish().map_err(|error| {
        BenchmarkError::Execution(format!(
            "invalid network benchmark model {}: {error:?}",
            case.id
        ))
    })
}

fn validate_paths(case: &NetworkCase) -> Result<(), BenchmarkError> {
    let missing_segment_count = case
        .demands
        .iter()
        .flat_map(|demand| demand.candidates.iter())
        .filter(|candidate| !candidate.reject)
        .map(|candidate| path_edges(case, candidate).missing_segment_count)
        .sum::<usize>();
    if missing_segment_count == 0 {
        Ok(())
    } else {
        Err(BenchmarkError::Execution(format!(
            "{} has {missing_segment_count} missing network path segment(s)",
            case.id
        )))
    }
}

fn conflicts(case: &NetworkCase) -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    let mut conflicts = Vec::new();
    for (left_index, left_demand) in case.demands.iter().enumerate() {
        for right_demand in case.demands.iter().skip(left_index + 1) {
            for left_candidate in &left_demand.candidates {
                for right_candidate in &right_demand.candidates {
                    if conflicting(
                        case,
                        left_demand,
                        left_candidate,
                        right_demand,
                        right_candidate,
                    ) {
                        conflicts.push((
                            left_demand.id,
                            left_candidate.id,
                            right_demand.id,
                            right_candidate.id,
                        ));
                    }
                }
            }
        }
    }
    conflicts
}

fn conflicting(
    case: &NetworkCase,
    left_demand: &Demand,
    left_candidate: &PathCandidate,
    right_demand: &Demand,
    right_candidate: &PathCandidate,
) -> bool {
    if left_candidate.reject || right_candidate.reject {
        return false;
    }
    let left_edges = path_edges(case, left_candidate).edges;
    let right_edges = path_edges(case, right_candidate).edges;
    for left_edge in left_edges {
        for right_edge in &right_edges {
            if left_edge.id == right_edge.id {
                let over_capacity = left_demand.bandwidth.saturating_add(right_demand.bandwidth)
                    > left_edge.capacity;
                let wavelength_reuse = left_candidate.wavelength.is_some()
                    && left_candidate.wavelength == right_candidate.wavelength;
                if over_capacity || wavelength_reuse {
                    return true;
                }
            }
        }
    }
    false
}

fn check_network_assignment(
    case: &NetworkCase,
    assignment: &CandidateSelectionAssignment,
) -> usize {
    let mut failures = 0_usize;
    let mut objective = NetworkObjective::default();
    let mut edge_loads = BTreeMap::<&'static str, i64>::new();
    let mut edge_wavelengths = BTreeMap::<(&'static str, &'static str), &'static str>::new();
    for demand in &case.demands {
        let Some(candidate_id) = assignment.get(demand.id) else {
            failures += 1_usize;
            continue;
        };
        let Some(candidate) = demand
            .candidates
            .iter()
            .find(|candidate| candidate.id == candidate_id.as_str())
        else {
            failures += 1_usize;
            continue;
        };
        if candidate.reject {
            failures += usize::from(demand.required);
            continue;
        }
        if candidate.nodes.first() != Some(&demand.source)
            || candidate.nodes.last() != Some(&demand.target)
        {
            failures += 1_usize;
        }
        objective.accepted_count += 1_usize;
        objective.profit += demand.profit;
        objective.path_cost += candidate.path_cost;
        objective.encoded_score += encoded_cost(demand, candidate);
        let resolved_path = path_edges(case, candidate);
        failures += resolved_path.missing_segment_count;
        for edge in resolved_path.edges {
            *edge_loads.entry(edge.id).or_default() += demand.bandwidth;
            if let Some(wavelength) = candidate.wavelength
                && let Some(_existing) =
                    edge_wavelengths.insert((edge.id, wavelength), candidate.id)
            {
                failures += 1_usize;
            }
        }
    }
    failures += case
        .edges
        .iter()
        .filter(|edge| edge_loads.get(edge.id).copied().unwrap_or_default() > edge.capacity)
        .count();
    failures += usize::from(case.expected.is_some_and(|expected| objective != expected));
    failures
}

fn path_edges<'case_ref>(
    case: &'case_ref NetworkCase,
    candidate: &PathCandidate,
) -> ResolvedPathEdges<'case_ref> {
    let mut edges = Vec::new();
    let mut missing_segment_count = 0_usize;
    for nodes in candidate.nodes.windows(2) {
        if let [left, right] = nodes {
            if let Some(edge) = case.edges.iter().find(|edge| edge.connects(left, right)) {
                edges.push(edge);
            } else {
                missing_segment_count += 1_usize;
            }
        }
    }
    ResolvedPathEdges {
        edges,
        missing_segment_count,
    }
}

struct ResolvedPathEdges<'case_ref> {
    edges: Vec<&'case_ref Edge>,
    missing_segment_count: usize,
}

impl Edge {
    fn connects(&self, left: &str, right: &str) -> bool {
        self.endpoints == (left, right) || self.endpoints == (right, left)
    }
}

const fn encoded_cost(demand: &Demand, candidate: &PathCandidate) -> i64 {
    if candidate.reject {
        0
    } else {
        candidate
            .path_cost
            .saturating_sub(demand.profit.saturating_mul(PROFIT_WEIGHT))
    }
}

fn candidate_ref(item: impl Into<EntityId>, candidate: impl Into<EntityId>) -> CandidateRef {
    CandidateRef::new(item, candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::benchmark::families::network::{optional_demand, path};

    #[test]
    fn network_model_build_rejects_missing_path_segments() {
        let case = NetworkCase {
            id: "network/missing-segment",
            edges: vec![Edge {
                id: "a-b",
                endpoints: ("a", "b"),
                capacity: 1,
            }],
            demands: vec![optional_demand(
                "d1",
                "a",
                "c",
                1,
                1,
                vec![path("broken", vec!["a", "b", "c"], 1)],
            )],
            expected: None,
            assignment_limit: 1,
        };

        let error = build_model(&case).expect_err("missing segment should fail");

        assert!(error.to_string().contains("missing network path segment"));
    }
}
