// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Example-crate quick benchmark cases.

use constraint_solver_core::{
    CandidateSelectionStatus, CheckerStatus, EvaluationStatus, LnsReport, ProofStatus, SearchReport,
};

use super::{
    BenchmarkCaseOutcome, BenchmarkExecutionOptions, ExpectedStatus, expected_status_from_cp,
    proof_status_from_cp,
};

pub(crate) fn nqueens() -> BenchmarkCaseOutcome {
    search_outcome(
        constraint_solver_example_nqueens::proof_report(),
        "conflicts",
    )
}

pub(crate) fn employee_scheduling() -> BenchmarkCaseOutcome {
    search_outcome(
        constraint_solver_example_employee_scheduling::proof_report(),
        "fairness-objective",
    )
}

pub(crate) fn ackley() -> BenchmarkCaseOutcome {
    search_outcome(constraint_solver_example_ackley::proof_report(), "energy")
}

pub(crate) fn diagram_route_path() -> BenchmarkCaseOutcome {
    let report = constraint_solver_example_diagram_synthetic::route_path_proof_report();
    let checker_status = CheckerStatus::from_failure_count(
        report
            .small_assignment_check
            .as_ref()
            .map_or(1, |check| check.failures.len()),
    );
    let proof_status = if report.small_backend.status() == CandidateSelectionStatus::Optimal {
        ProofStatus::ProvenOptimal
    } else {
        ProofStatus::Unknown
    };
    BenchmarkCaseOutcome::checked(
        expected_status_from_cp(&report.small_backend.status()),
        report
            .small_backend
            .score()
            .and_then(super::objective_value),
        proof_status,
        checker_status,
    )
    .with_scores(
        report.small_applied_score.clone(),
        report.small_applied_score,
    )
}

pub(crate) fn diagram_cp_repair(
    options: BenchmarkExecutionOptions,
) -> Result<BenchmarkCaseOutcome, crate::benchmark::BenchmarkError> {
    let report = constraint_solver_example_diagram_synthetic::cp_repair_proof_report()
        .map_err(diagram_execution_error)?;
    let checker_status = CheckerStatus::from_failure_count(
        usize::from(!report.small_final_assignment_check.valid)
            .saturating_add(report.small_final_assignment_check.failures.len()),
    );
    let mut outcome = lns_outcome(report.small_backend, options);
    outcome.checker_status = checker_status;
    Ok(outcome)
}

pub(crate) fn diagram_lns_shared_lane(
    options: BenchmarkExecutionOptions,
) -> Result<BenchmarkCaseOutcome, crate::benchmark::BenchmarkError> {
    constraint_solver_example_diagram_synthetic::lns_proof_report()
        .map(|report| lns_outcome(report, options))
        .map_err(diagram_execution_error)
}

pub(crate) fn diagram_layout_label_placement() -> BenchmarkCaseOutcome {
    let report = constraint_solver_example_diagram_synthetic::layout_choice_proof_report();
    let checker_status = if report.label_placement.small_applied_score.status
        == EvaluationStatus::ModelFeasible
        && report.label_placement.small_backend.status() == CandidateSelectionStatus::Optimal
    {
        CheckerStatus::Valid
    } else {
        CheckerStatus::Invalid { failure_count: 1 }
    };
    BenchmarkCaseOutcome::checked(
        expected_status_from_cp(&report.label_placement.small_backend.status()),
        report
            .label_placement
            .small_backend
            .score()
            .and_then(super::objective_value),
        proof_status_from_cp(&report.label_placement.small_backend.status()),
        checker_status,
    )
    .with_scores(
        report.label_placement.small_applied_score.clone(),
        report.label_placement.small_applied_score,
    )
}

fn search_outcome(report: SearchReport, objective_level: &str) -> BenchmarkCaseOutcome {
    let checker_status = if report.final_score.status == EvaluationStatus::ModelFeasible {
        CheckerStatus::Valid
    } else {
        CheckerStatus::Invalid { failure_count: 1 }
    };
    BenchmarkCaseOutcome::checked(
        ExpectedStatus::Satisfiable,
        super::level_value(&report.final_score.score, objective_level),
        ProofStatus::Feasible,
        checker_status,
    )
    .with_scores(report.initial_score, report.final_score)
}

fn lns_outcome(report: LnsReport, options: BenchmarkExecutionOptions) -> BenchmarkCaseOutcome {
    let checker_status = if report.best_score.status == EvaluationStatus::ModelFeasible {
        CheckerStatus::Valid
    } else {
        CheckerStatus::Invalid { failure_count: 1 }
    };
    let score_before = report.seed_score.clone();
    let score_after = report.best_score.clone();
    let outcome = BenchmarkCaseOutcome::checked(
        ExpectedStatus::Satisfiable,
        super::objective_value(&report.best_score.score),
        ProofStatus::Feasible,
        checker_status,
    )
    .with_scores(score_before, score_after);
    if options.include_lns_report {
        outcome.with_lns_report(report)
    } else {
        outcome
    }
}

fn diagram_execution_error(
    error: Box<constraint_solver_core::LnsRunError>,
) -> crate::benchmark::BenchmarkError {
    crate::benchmark::BenchmarkError::Execution(format!("diagram synthetic LNS failed: {error}"))
}
