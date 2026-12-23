// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Candidate-selection quick benchmark cases.

use constraint_solver_conflict_graph_backend::ConflictGraphCandidateSelectionBackend;
use constraint_solver_core::{
    CandidateRef, CandidateSelectionBackend, CheckerStatus, CpSolveBudget, CpSolveStatus,
    ModelBuilder, ModelIr, SmallCandidateSelectionBackend, SolveAssignment, SolveBackendReport,
    SolveRequest, check_candidate_selection_assignment,
};

use super::{BenchmarkCaseOutcome, BenchmarkError, expected_status_from_cp, proof_status_from_cp};

pub(crate) fn exact_one_no_cost() -> Result<BenchmarkCaseOutcome, BenchmarkError> {
    let mut builder = ModelBuilder::new("quick-candidate-exact-one-no-cost");
    add_choice_item(&mut builder, "slot", ["a", "b"]);
    run_candidate_case(CandidateQuickCase {
        id: "candidate-selection/exact-one-no-cost",
        model: finish(builder)?,
        assignment_limit: 2,
    })
}

pub(crate) fn hard_conflict_lowest_cost() -> Result<BenchmarkCaseOutcome, BenchmarkError> {
    let mut builder = ModelBuilder::new("quick-candidate-hard-conflict-lowest-cost");
    add_choice_item(&mut builder, "left", ["a", "b"]);
    add_choice_item(&mut builder, "right", ["a", "b"]);
    builder
        .add_forbidden_pair(candidate("left", "a"), candidate("right", "a"))
        .add_candidate_cost(candidate("left", "a"), "left:a", 1, 0, "left a")
        .add_candidate_cost(candidate("left", "b"), "left:b", 1, 10, "left b")
        .add_candidate_cost(candidate("right", "a"), "right:a", 1, 0, "right a")
        .add_candidate_cost(candidate("right", "b"), "right:b", 1, 2, "right b");
    run_candidate_case(CandidateQuickCase {
        id: "candidate-selection/hard-conflict-lowest-cost",
        model: finish(builder)?,
        assignment_limit: 4,
    })
}

pub(crate) fn optional_cost_defaults_to_zero() -> Result<BenchmarkCaseOutcome, BenchmarkError> {
    let mut builder = ModelBuilder::new("quick-candidate-optional-cost");
    add_choice_item(&mut builder, "choice", ["free", "paid"]);
    builder.add_candidate_cost(
        candidate("choice", "paid"),
        "choice:paid",
        1,
        7,
        "paid choice cost",
    );
    run_candidate_case(CandidateQuickCase {
        id: "candidate-selection/optional-cost-defaults-to-zero",
        model: finish(builder)?,
        assignment_limit: 2,
    })
}

pub(crate) fn no_cost_conflict() -> Result<BenchmarkCaseOutcome, BenchmarkError> {
    let mut builder = ModelBuilder::new("quick-candidate-no-cost-conflict");
    add_choice_item(&mut builder, "left", ["a", "b"]);
    add_choice_item(&mut builder, "right", ["a", "b"]);
    builder.add_forbidden_pair(candidate("left", "a"), candidate("right", "a"));
    run_candidate_case(CandidateQuickCase {
        id: "candidate-selection/no-cost-conflict",
        model: finish(builder)?,
        assignment_limit: 4,
    })
}

pub(crate) fn graph_coloring_conflict_graph() -> Result<BenchmarkCaseOutcome, BenchmarkError> {
    let mut builder = ModelBuilder::new("quick-candidate-graph-coloring-conflict-graph");
    for vertex in 0_usize..4_usize {
        let item = format!("vertex-{vertex:02}");
        builder
            .add_choice_item(item.as_str(), ["color-00", "color-01", "color-02"])
            .add_exact_one(item.as_str());
    }
    for (left, right) in [(0_usize, 1_usize), (1, 2), (2, 3), (3, 0)] {
        for color in 0_usize..3_usize {
            builder.add_forbidden_pair(
                CandidateRef::new(format!("vertex-{left:02}"), format!("color-{color:02}")),
                CandidateRef::new(format!("vertex-{right:02}"), format!("color-{color:02}")),
            );
        }
    }
    run_candidate_case_with_backend(
        CandidateQuickCase {
            id: "candidate-selection/graph-coloring/conflict-graph",
            model: finish(builder)?,
            assignment_limit: 16,
        },
        &ConflictGraphCandidateSelectionBackend,
    )
}

pub(crate) fn infeasible_singleton_conflict() -> Result<BenchmarkCaseOutcome, BenchmarkError> {
    let mut builder = ModelBuilder::new("quick-candidate-infeasible-singleton-conflict");
    add_choice_item(&mut builder, "left", ["only"]);
    add_choice_item(&mut builder, "right", ["only"]);
    builder.add_forbidden_pair(candidate("left", "only"), candidate("right", "only"));
    run_candidate_case(CandidateQuickCase {
        id: "candidate-selection/infeasible-singleton-conflict",
        model: finish(builder)?,
        assignment_limit: 1,
    })
}

pub(crate) fn negative_cost() -> Result<BenchmarkCaseOutcome, BenchmarkError> {
    let mut builder = ModelBuilder::new("quick-candidate-negative-cost");
    add_choice_item(&mut builder, "discount", ["cheap", "base"]);
    builder.add_candidate_cost(
        candidate("discount", "cheap"),
        "discount:cheap",
        1,
        -5,
        "negative cost is a reward-like solver estimate",
    );
    run_candidate_case(CandidateQuickCase {
        id: "candidate-selection/negative-cost",
        model: finish(builder)?,
        assignment_limit: 2,
    })
}

struct CandidateQuickCase {
    id: &'static str,
    model: ModelIr,
    assignment_limit: u64,
}

fn run_candidate_case(case: CandidateQuickCase) -> Result<BenchmarkCaseOutcome, BenchmarkError> {
    run_candidate_case_with_backend(case, &SmallCandidateSelectionBackend)
}

fn run_candidate_case_with_backend(
    case: CandidateQuickCase,
    backend: &dyn CandidateSelectionBackend,
) -> Result<BenchmarkCaseOutcome, BenchmarkError> {
    let lowering = case
        .model
        .lower_to_candidate_selection_problem()
        .map_err(|error| {
            BenchmarkError::Execution(format!(
                "{} failed candidate-selection lowering: {error:?}",
                case.id
            ))
        })?;
    let report = SolveRequest::candidate_selection(&case.model, backend)
        .with_budget(CpSolveBudget::assignment_limit(case.assignment_limit))
        .solve();
    let backend_report = match report.backend_report.as_ref() {
        Some(SolveBackendReport::CandidateSelection(backend_report)) => Some(backend_report),
        Some(SolveBackendReport::ExactCp(_)) => {
            return Err(BenchmarkError::Execution(format!(
                "{} solved through the wrong backend target",
                case.id
            )));
        }
        None => None,
    };
    let checker_status = match (&report.status, &report.assignment) {
        (
            CpSolveStatus::Optimal | CpSolveStatus::Feasible,
            Some(SolveAssignment::CandidateSelection(assignment)),
        ) => {
            let check =
                check_candidate_selection_assignment(&lowering.problem, assignment, case.id);
            CheckerStatus::from_failure_count(check.failures.len())
        }
        (CpSolveStatus::Infeasible, None) => CheckerStatus::Valid,
        _other => CheckerStatus::Invalid { failure_count: 1 },
    };
    Ok(BenchmarkCaseOutcome::checked(
        expected_status_from_cp(&report.status),
        backend_report
            .and_then(|candidate_report| candidate_report.score())
            .and_then(super::objective_value),
        proof_status_from_cp(&report.status),
        checker_status,
    ))
}

fn add_choice_item<const N: usize>(
    builder: &mut ModelBuilder,
    item: &'static str,
    candidates: [&'static str; N],
) {
    builder
        .add_choice_item(item, candidates)
        .add_exact_one(item);
}

fn candidate(item: &str, candidate: &str) -> CandidateRef {
    CandidateRef::new(item, candidate)
}

fn finish(builder: ModelBuilder) -> Result<ModelIr, BenchmarkError> {
    builder.finish().map_err(|error| {
        BenchmarkError::Execution(format!("invalid candidate benchmark model: {error:?}"))
    })
}
