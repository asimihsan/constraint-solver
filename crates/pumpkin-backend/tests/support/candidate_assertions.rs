// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Shared assertions for Pumpkin candidate-selection reports.

#![allow(
    dead_code,
    unreachable_pub,
    reason = "path-imported test crates use different subsets of these shared assertions"
)]

use constraint_solver_core::{
    AdapterLimitation, CandidateSelectionProblem, CandidateSelectionReport,
    CandidateSelectionStatus, ModelSupportReport, check_candidate_selection_assignment,
};

pub fn assert_valid_candidate_report(
    problem: &CandidateSelectionProblem,
    report: &CandidateSelectionReport,
    label: &str,
) {
    match report.status() {
        CandidateSelectionStatus::Optimal | CandidateSelectionStatus::Feasible => {
            let Some(assignment) = report.assignment() else {
                assert!(
                    report.assignment().is_some(),
                    "{label} should include an assignment from {}",
                    report.backend()
                );
                return;
            };
            let check = check_candidate_selection_assignment(problem, assignment, label);
            assert!(
                check.valid,
                "{label} checker failures from {}: {:?}",
                report.backend(),
                check.failures
            );
            assert_eq!(
                check.score.as_ref().map(|score| score.score.clone()),
                report.score().cloned(),
                "{label} {} score should match independent checker",
                report.backend()
            );
        }
        CandidateSelectionStatus::Infeasible
        | CandidateSelectionStatus::Unknown
        | CandidateSelectionStatus::Unsupported { .. } => {
            assert_eq!(
                report.assignment(),
                None,
                "{label} {} should not attach an assignment to {:?}",
                report.backend(),
                report.status()
            );
        }
    }
}

pub fn assert_limitation(support: &ModelSupportReport, limitation: AdapterLimitation, label: &str) {
    assert!(
        !support.supported,
        "{label} should be rejected at capability preflight: {support:?}"
    );
    assert!(
        support
            .diagnostics
            .iter()
            .any(|issue| issue.adapter_limitation == Some(limitation)),
        "{label} should report {limitation:?}: {:?}",
        support.diagnostics
    );
}
