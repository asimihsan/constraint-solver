// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generated network-allocation corpus fixtures and checker tests.

#![allow(
    clippy::panic,
    reason = "Corpus tests use explicit panic branches for unexpected setup failures."
)]

use constraint_solver_core::{
    CandidateSelectionAssignment, CpSolveBudget, EntityId, SmallCandidateSelectionBackend,
    SolveAssignment, SolveBackendReport, SolveRequest, check_candidate_selection_assignment,
};

#[path = "support/network_allocation.rs"]
mod network_allocation;

use network_allocation::{
    NetworkCheckFailureKind, NetworkFamily, NetworkFixture, NetworkNeighborhoodDetail,
    NetworkNeighborhoodKind, fixtures, routing_wavelength_assignment,
};

#[test]
fn generated_network_allocation_fixtures_solve_and_check() {
    for fixture in fixtures() {
        assert_network_family_matches_fixture_id(&fixture);
        let model = fixture.build_model();
        let Ok(lowering) = model.lower_to_candidate_selection_problem() else {
            panic!("{} should lower to candidate selection", fixture.id);
        };
        let oracle = fixture.oracle();
        let report = SolveRequest::candidate_selection(&model, &SmallCandidateSelectionBackend)
            .with_budget(CpSolveBudget::assignment_limit(oracle.assignments_visited))
            .solve();

        assert_eq!(report.status, fixture.expected_status, "{}", fixture.id);
        assert_eq!(oracle.status, fixture.expected_status, "{}", fixture.id);
        assert_eq!(
            oracle.objective, fixture.expected_objective,
            "{}",
            fixture.id
        );
        let backend_report = match report.backend_report.as_ref() {
            Some(SolveBackendReport::CandidateSelection(candidate_report)) => candidate_report,
            Some(SolveBackendReport::ExactCp(_)) => {
                panic!("{} solved through the wrong backend target", fixture.id)
            }
            None => {
                assert!(fixture.expected_objective.is_none(), "{}", fixture.id);
                continue;
            }
        };
        assert_eq!(
            backend_report.assignments_visited(),
            Some(oracle.assignments_visited),
            "{}",
            fixture.id
        );
        if fixture.expected_objective.is_none() {
            assert_eq!(backend_report.assignment(), None, "{}", fixture.id);
            assert_eq!(backend_report.score(), None, "{}", fixture.id);
            assert_eq!(report.assignment, None, "{}", fixture.id);
            continue;
        }
        let Some(SolveAssignment::CandidateSelection(assignment)) = report.assignment.as_ref()
        else {
            panic!("{} should expose a public assignment", fixture.id);
        };
        assert_generic_candidate_selection_assignment(&fixture, &lowering.problem, assignment);
        assert_network_assignment(&fixture, assignment);
        assert_eq!(
            backend_report
                .score()
                .as_ref()
                .and_then(|score| score.values().last().copied()),
            fixture
                .expected_objective
                .map(|objective| objective.encoded_score),
            "{}",
            fixture.id
        );
        for (demand, expected_candidate) in &fixture.expected_selection {
            assert_eq!(
                assignment.get(*demand),
                Some(&EntityId::from(*expected_candidate)),
                "{}",
                fixture.id
            );
        }
    }
}

#[test]
fn network_allocation_checker_reports_named_failures() {
    let fixture = routing_wavelength_assignment();
    let mut assignment = CandidateSelectionAssignment::default();
    assignment.insert(EntityId::from("r1"), EntityId::from("00-upper-w0"));
    assignment.insert(EntityId::from("r2"), EntityId::from("00-upper-w0"));

    let report = fixture.check_assignment(&assignment, None);

    assert!(!report.valid(), "checker should reject wavelength reuse");
    assert!(report.failures.iter().any(|failure| {
        failure.kind == NetworkCheckFailureKind::WavelengthReuse
            && failure.edge.as_deref() == Some("a-b")
            && failure.wavelength.as_deref() == Some("w0")
            && failure.demand == Some("r2")
            && failure.path.as_deref() == Some("00-upper-w0")
    }));
}

#[test]
fn network_allocation_fixtures_define_lns_neighborhood_seed_kinds() {
    let seeds = fixtures()
        .into_iter()
        .flat_map(|fixture| fixture.neighborhood_seeds)
        .collect::<Vec<_>>();
    let mut kinds = seeds
        .iter()
        .map(network_allocation::NetworkNeighborhoodSeed::kind)
        .collect::<Vec<_>>();
    kinds.sort();
    kinds.dedup();

    assert_eq!(
        kinds,
        [
            NetworkNeighborhoodKind::CongestedEdge,
            NetworkNeighborhoodKind::GraphRegion,
            NetworkNeighborhoodKind::LongOrExpensivePaths,
            NetworkNeighborhoodKind::RejectedPlusOverlappingAccepted,
            NetworkNeighborhoodKind::Wavelength,
            NetworkNeighborhoodKind::RandomFiveToTwentyPercent,
            NetworkNeighborhoodKind::HeavyCandidatePathOverlap,
        ],
    );
    assert!(
        seeds.iter().any(|seed| matches!(
            &seed.detail,
            NetworkNeighborhoodDetail::CongestedEdge { edge: "a-b" }
        )),
        "seed evidence should name the congested edge"
    );
    assert!(
        seeds.iter().any(|seed| matches!(
            &seed.detail,
            NetworkNeighborhoodDetail::Wavelength {
                wavelength: "w0",
                edge: "a-b"
            }
        )),
        "seed evidence should name the contested wavelength and edge"
    );
}

fn assert_generic_candidate_selection_assignment(
    fixture: &NetworkFixture,
    problem: &constraint_solver_core::CandidateSelectionProblem,
    assignment: &CandidateSelectionAssignment,
) {
    let generic_check = check_candidate_selection_assignment(problem, assignment, fixture.id);
    assert!(
        generic_check.valid,
        "{} generic checker failures: {:?}",
        fixture.id, generic_check.failures
    );
}

fn assert_network_assignment(fixture: &NetworkFixture, assignment: &CandidateSelectionAssignment) {
    let network_check = fixture.check_assignment(assignment, fixture.expected_objective);
    assert!(
        network_check.valid(),
        "{} network checker failures: {:?}",
        fixture.id,
        network_check.failures
    );
}

fn assert_network_family_matches_fixture_id(fixture: &NetworkFixture) {
    match fixture.family {
        NetworkFamily::CircuitAllocationCandidatePaths => {
            assert!(
                fixture
                    .id
                    .starts_with("circuit_allocation_candidate_paths/"),
                "{} should use the circuit-allocation family prefix",
                fixture.id
            );
        }
        NetworkFamily::EdgeDisjointPaths => {
            assert!(
                fixture.id.starts_with("edge_disjoint_paths/"),
                "{} should use the edge-disjoint-paths family prefix",
                fixture.id
            );
        }
        NetworkFamily::RoutingWavelengthAssignment => {
            assert!(
                fixture.id.starts_with("routing_wavelength_assignment/"),
                "{} should use the RWA family prefix",
                fixture.id
            );
        }
    }
}
