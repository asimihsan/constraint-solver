// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_core::{CandidateSelectionStatus, CpSolveStatus};

use super::*;

#[test]
fn proof_resolves_shared_lanes() {
    let report = proof_report();

    assert!(report.initial_score.score.values()[0] > report.final_score.score.values()[0]);
    assert_eq!(report.final_score.score.values(), &[0, 0]);
    assert!(report.accepted_count > 0);
    assert!(report.rejected_count > 0);
}

#[test]
fn exact_backend_assignment_can_update_diagram_domain() {
    let report =
        diagram_proof_report().unwrap_or_else(|error| panic!("diagram proof should run: {error}"));
    assert!(
        report
            .exact_assignment_check
            .as_ref()
            .is_some_and(|check| check.valid),
        "checker failures: {:?}",
        report.exact_assignment_check
    );

    assert_eq!(report.exact_solve.status(), CpSolveStatus::Optimal);
    assert_eq!(report.exact_applied_score.score.values(), &[0, 0]);
}

#[test]
fn candidate_selection_assignment_can_update_diagram_domain() {
    let report =
        diagram_proof_report().unwrap_or_else(|error| panic!("diagram proof should run: {error}"));
    assert!(
        report
            .candidate_selection_assignment_check
            .as_ref()
            .is_some_and(|check| check.valid),
        "checker failures: {:?}",
        report.candidate_selection_assignment_check
    );

    assert_eq!(
        report.candidate_selection.status(),
        CandidateSelectionStatus::Optimal
    );
    assert_eq!(
        report.candidate_selection_applied_score.score.values(),
        &[0, 0]
    );
}
