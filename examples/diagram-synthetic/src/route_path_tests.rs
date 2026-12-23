// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_core::CandidateSelectionStatus;

use super::*;

#[test]
fn route_path_candidate_problem_is_valid() {
    let problem = route_path_fixture().candidate_selection_problem();

    assert_eq!(problem.validate(), Ok(()));
    assert_eq!(problem.items.len(), 2);
    assert_eq!(problem.conflicts.len(), 2);
    assert_eq!(problem.costs.len(), 4);
    assert_eq!(problem.items[0].candidates.len(), 2);
    assert_eq!(problem.items[1].candidates.len(), 2);
}

#[test]
fn route_path_candidate_selection_matches_small_and_pumpkin_backends() {
    let report = route_path_proof_report();

    assert_eq!(
        report.small_backend.status(),
        CandidateSelectionStatus::Optimal
    );
    assert_eq!(
        report.pumpkin_backend.status(),
        CandidateSelectionStatus::Optimal
    );
    assert_eq!(
        report.pumpkin_backend.assignment(),
        report.small_backend.assignment()
    );
    assert_eq!(report.pumpkin_backend.score(), report.small_backend.score());

    let Some(assignment) = report.small_backend.assignment() else {
        panic!("small backend should select full route path candidates");
    };
    assert!(
        report
            .small_assignment_check
            .as_ref()
            .is_some_and(|check| check.valid),
        "checker failures: {:?}",
        report.small_assignment_check
    );
    assert!(
        report
            .pumpkin_assignment_check
            .as_ref()
            .is_some_and(|check| check.valid),
        "checker failures: {:?}",
        report.pumpkin_assignment_check
    );
    assert_eq!(
        assignment.get(ROUTE_A),
        Some(&EntityId::from(PATH_A_DIRECT))
    );
    assert_eq!(
        assignment.get(ROUTE_B),
        Some(&EntityId::from(PATH_B_OUTSIDE))
    );
}

#[test]
fn selected_route_paths_apply_back_to_domain_and_rescore() {
    let report = route_path_proof_report();

    assert_eq!(report.small_applied_score, report.pumpkin_applied_score);
    assert_eq!(report.small_applied_score.score.values(), &[0, 9]);
    assert_eq!(
        report
            .small_backend
            .score()
            .map(constraint_solver_core::MultiLevelScore::values),
        Some(&[0, 9][..])
    );
}
