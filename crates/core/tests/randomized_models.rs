// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::panic,
    reason = "Randomized regression tests use explicit panic branches for invalid fixtures."
)]

//! Deterministic randomized model regression tests.

use constraint_solver_core::{
    CandidateSelectionBackend as _, CandidateSelectionProblem, CandidateSelectionReport,
    CandidateSelectionSolveRequest, CandidateSelectionStatus, ConstraintBackend as _,
    CpSolveBudget, SmallCandidateSelectionBackend, SmallFiniteDomainBackend,
    ValidatedCandidateModel, check_candidate_selection_assignment, check_cp_assignment,
};

#[path = "support/candidate_oracle.rs"]
mod candidate_oracle;
#[path = "support/cp_oracle.rs"]
mod cp_oracle;
#[path = "support/exhaustive_indexes.rs"]
mod exhaustive_indexes;
#[path = "support/randomized_models.rs"]
mod randomized_models;

use std::num::NonZeroU64;

use candidate_oracle::run_candidate_oracle;
use cp_oracle::{CpOracleOptions, check_cp_report_with_oracle};
use randomized_models::{
    ExpectedSupportTier, generated_candidate_cases, generated_cp_cases, stable_hash,
};

#[test]
fn generated_model_metadata_is_reproducible() {
    let cp_cases = generated_cp_cases();
    let candidate_cases = generated_candidate_cases();

    assert_eq!(cp_cases, generated_cp_cases());
    assert_eq!(candidate_cases, generated_candidate_cases());
    for case in cp_cases.iter().chain(candidate_cases.iter()) {
        assert_eq!(case.metadata.model_hash, stable_hash(&case.model));
        assert!(case.metadata.seed > 0);
        assert!(
            case.metadata
                .label()
                .contains(case.metadata.generator_family),
            "metadata label should include family for {:?}",
            case.metadata
        );
    }
    assert!(
        cp_cases
            .iter()
            .all(|case| { case.metadata.expected_support == ExpectedSupportTier::FiniteDomainCp })
    );
    assert!(
        candidate_cases.iter().all(|case| {
            case.metadata.expected_support == ExpectedSupportTier::CandidateSelection
        })
    );
}

#[test]
fn randomized_cp_models_match_oracle_and_checker() {
    for case in generated_cp_cases() {
        let label = case.metadata.label();
        let Ok(lowering) = case.model.lower_to_cp_model() else {
            panic!("{label} should lower to finite-domain CP");
        };
        let Some(max_assignments) = NonZeroU64::new(case.assignment_limit) else {
            panic!("{label} should have a non-zero assignment limit");
        };
        let budget = CpSolveBudget::assignment_limit(case.assignment_limit);
        let support = SmallFiniteDomainBackend.support_report(&lowering.model, budget);
        assert!(
            support.supported,
            "{label} should be supported: {support:?}"
        );

        let report = SmallFiniteDomainBackend.solve(&lowering.model, budget);
        let oracle_options = CpOracleOptions::assignment_limit(max_assignments);
        let comparison =
            check_cp_report_with_oracle(&lowering.model, &report, oracle_options, label);

        assert_eq!(
            comparison.oracle_status(),
            &case.expected_status,
            "{}",
            case.metadata.label()
        );
        assert_eq!(
            comparison.oracle_assignments_visited(),
            case.assignment_limit,
            "{}",
            case.metadata.label()
        );
        assert!(
            comparison.oracle_feasible_count() > 0,
            "{} should have at least one feasible assignment",
            case.metadata.label()
        );
        assert!(
            comparison.oracle_score().is_some(),
            "{}",
            case.metadata.label()
        );
        assert!(
            comparison.assignment_check().is_some(),
            "{} should include checker details for a solved report",
            case.metadata.label()
        );
        assert_eq!(
            report.status(),
            case.expected_status,
            "{}",
            case.metadata.label()
        );
        assert!(
            comparison.valid(),
            "{} oracle comparison failures: {:?}",
            case.metadata.label(),
            comparison.failures()
        );
        if let Some(assignment) = report.assignment() {
            let check = check_cp_assignment(&lowering.model, assignment, case.metadata.label());
            assert!(
                check.valid,
                "{} checker failures: {:?}",
                case.metadata.label(),
                check.failures
            );
            assert_eq!(
                check.score.as_ref(),
                report.score(),
                "{}",
                case.metadata.label()
            );
        }
    }
}

#[test]
fn randomized_candidate_models_match_oracle_and_checker() {
    for case in generated_candidate_cases() {
        let label = case.metadata.label();
        let Ok(lowering) = case.model.lower_to_candidate_selection_problem() else {
            panic!("{label} should lower to candidate selection");
        };
        let budget = CpSolveBudget::assignment_limit(case.assignment_limit);
        let request = CandidateSelectionSolveRequest::builder()
            .model(ValidatedCandidateModel::new(&lowering.problem).expect("valid generated model"))
            .budget(budget)
            .build();
        let report = SmallCandidateSelectionBackend
            .solve_request(request)
            .into_report();
        let oracle = run_candidate_oracle(&lowering.problem, case.assignment_limit);

        assert_eq!(report.status(), case.expected_status, "{label}");
        assert_eq!(oracle.status(), &case.expected_status, "{label}");
        assert_eq!(
            report.assignments_visited(),
            Some(oracle.assignments_visited()),
            "{label}"
        );
        assert_eq!(report.score(), oracle.score(), "{label}");
        assert_valid_candidate_report(&lowering.problem, &report, &case.metadata.label());
    }
}

fn assert_valid_candidate_report(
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
                check.score.map(|score| score.score),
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
            assert_eq!(
                report.score(),
                None,
                "{label} {} should not attach a score to {:?}",
                report.backend(),
                report.status()
            );
        }
    }
}
