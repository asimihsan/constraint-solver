// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::panic,
    reason = "Corpus tests use explicit panic branches for unexpected setup failures."
)]

//! Tiny candidate-selection corpus fixtures and modeling-DX pressure tests.

use constraint_solver_core::{
    CandidateRef, CandidateSelectionProblem, CpSolveBudget, CpSolveStatus, EntityId, ModelBuilder,
    ModelIr, SmallCandidateSelectionBackend, SolveAssignment, SolveBackendReport, SolveReport,
    SolveRequest, check_candidate_selection_assignment,
};

#[path = "support/candidate_oracle.rs"]
mod candidate_oracle;
#[path = "support/exhaustive_indexes.rs"]
mod exhaustive_indexes;

use candidate_oracle::run_candidate_oracle;

#[derive(Debug)]
struct CandidateCorpusCase {
    id: &'static str,
    model: ModelIr,
    expected_status: CpSolveStatus,
    expected_soft_score: Option<i64>,
    expected_assignments_visited: u64,
    expected_feasible_count: u64,
    expected_selection: Vec<(&'static str, &'static str)>,
}

#[test]
fn candidate_selection_corpus_matches_golden_status_scores_and_counts() {
    for case in [
        exact_one_no_cost_case(),
        hard_conflict_lowest_cost_case(),
        optional_cost_defaults_to_zero_case(),
        no_cost_conflict_case(),
        infeasible_singleton_conflict_case(),
        negative_cost_case(),
    ] {
        assert_candidate_corpus_case(case);
    }
}

fn assert_candidate_corpus_case(case: CandidateCorpusCase) {
    let Ok(lowering) = case.model.lower_to_candidate_selection_problem() else {
        panic!("{} should lower to candidate selection", case.id);
    };
    let report = SolveRequest::candidate_selection(&case.model, &SmallCandidateSelectionBackend)
        .with_budget(CpSolveBudget::assignment_limit(
            case.expected_assignments_visited,
        ))
        .solve();
    let oracle = run_candidate_oracle(&lowering.problem, case.expected_assignments_visited);

    assert_eq!(report.status, case.expected_status, "{}", case.id);
    assert_eq!(oracle.status(), &case.expected_status, "{}", case.id);
    assert_eq!(
        oracle.feasible_count(),
        case.expected_feasible_count,
        "{}",
        case.id
    );
    let backend_report = match report.backend_report.as_ref() {
        Some(SolveBackendReport::CandidateSelection(backend_report)) => backend_report,
        Some(SolveBackendReport::ExactCp(_)) => {
            panic!("{} solved through the wrong backend target", case.id)
        }
        None => {
            assert_eq!(
                case.expected_status,
                CpSolveStatus::Infeasible,
                "{}",
                case.id
            );
            return;
        }
    };
    assert_eq!(
        backend_report.assignments_visited(),
        Some(case.expected_assignments_visited),
        "{}",
        case.id
    );
    assert_eq!(
        oracle.assignments_visited(),
        case.expected_assignments_visited,
        "{}",
        case.id
    );
    assert_eq!(
        backend_report
            .score()
            .as_ref()
            .map(|score| score.values().to_vec()),
        case.expected_soft_score.map(|score| vec![0, score]),
        "{}",
        case.id
    );

    match (&backend_report.assignment(), case.expected_soft_score) {
        (Some(assignment), Some(expected_soft_score)) => {
            let check =
                check_candidate_selection_assignment(&lowering.problem, assignment, case.id);
            assert!(
                check.valid,
                "{} checker failures: {:?}",
                case.id, check.failures
            );
            assert_eq!(
                check
                    .score
                    .as_ref()
                    .map(|score| score.score.values().to_vec()),
                Some(vec![0, expected_soft_score]),
                "{}",
                case.id
            );
            assert_eq!(
                oracle.score().map(|score| score.values().to_vec()),
                Some(vec![0, expected_soft_score]),
                "{}",
                case.id
            );
            assert_public_selection(&report, &lowering.problem, &case);
        }
        (None, None) => {
            assert_eq!(backend_report.score(), None, "{}", case.id);
        }
        _ => panic!("{} emitted an unexpected assignment/score shape", case.id),
    }
}

fn exact_one_no_cost_case() -> CandidateCorpusCase {
    let mut builder = ModelBuilder::new("corpus-candidate-exact-one-no-cost");
    add_choice_item(&mut builder, "slot", ["a", "b"]);

    CandidateCorpusCase {
        id: "candidate-selection/exact-one-no-cost",
        model: finish(builder),
        expected_status: CpSolveStatus::Optimal,
        expected_soft_score: Some(0),
        expected_assignments_visited: 2,
        expected_feasible_count: 2,
        expected_selection: Vec::new(),
    }
}

fn hard_conflict_lowest_cost_case() -> CandidateCorpusCase {
    let mut builder = ModelBuilder::new("corpus-candidate-hard-conflict-lowest-cost");
    add_choice_item(&mut builder, "left", ["a", "b"]);
    add_choice_item(&mut builder, "right", ["a", "b"]);
    builder
        .add_forbidden_pair(candidate("left", "a"), candidate("right", "a"))
        .add_candidate_cost(candidate("left", "a"), "left:a", 1, 0, "left a")
        .add_candidate_cost(candidate("left", "b"), "left:b", 1, 10, "left b")
        .add_candidate_cost(candidate("right", "a"), "right:a", 1, 0, "right a")
        .add_candidate_cost(candidate("right", "b"), "right:b", 1, 2, "right b");

    CandidateCorpusCase {
        id: "candidate-selection/hard-conflict-lowest-cost",
        model: finish(builder),
        expected_status: CpSolveStatus::Optimal,
        expected_soft_score: Some(2),
        expected_assignments_visited: 4,
        expected_feasible_count: 3,
        expected_selection: vec![("left", "a"), ("right", "b")],
    }
}

fn optional_cost_defaults_to_zero_case() -> CandidateCorpusCase {
    let mut builder = ModelBuilder::new("corpus-candidate-optional-cost");
    add_choice_item(&mut builder, "choice", ["free", "paid"]);
    builder.add_candidate_cost(
        candidate("choice", "paid"),
        "choice:paid",
        1,
        7,
        "paid choice cost",
    );

    CandidateCorpusCase {
        id: "candidate-selection/optional-cost-defaults-to-zero",
        model: finish(builder),
        expected_status: CpSolveStatus::Optimal,
        expected_soft_score: Some(0),
        expected_assignments_visited: 2,
        expected_feasible_count: 2,
        expected_selection: vec![("choice", "free")],
    }
}

fn no_cost_conflict_case() -> CandidateCorpusCase {
    let mut builder = ModelBuilder::new("corpus-candidate-no-cost-conflict");
    add_choice_item(&mut builder, "left", ["a", "b"]);
    add_choice_item(&mut builder, "right", ["a", "b"]);
    builder.add_forbidden_pair(candidate("left", "a"), candidate("right", "a"));

    CandidateCorpusCase {
        id: "candidate-selection/no-cost-conflict",
        model: finish(builder),
        expected_status: CpSolveStatus::Optimal,
        expected_soft_score: Some(0),
        expected_assignments_visited: 4,
        expected_feasible_count: 3,
        expected_selection: Vec::new(),
    }
}

fn infeasible_singleton_conflict_case() -> CandidateCorpusCase {
    let mut builder = ModelBuilder::new("corpus-candidate-infeasible-singleton-conflict");
    add_choice_item(&mut builder, "left", ["only"]);
    add_choice_item(&mut builder, "right", ["only"]);
    builder.add_forbidden_pair(candidate("left", "only"), candidate("right", "only"));

    CandidateCorpusCase {
        id: "candidate-selection/infeasible-singleton-conflict",
        model: finish(builder),
        expected_status: CpSolveStatus::Infeasible,
        expected_soft_score: None,
        expected_assignments_visited: 1,
        expected_feasible_count: 0,
        expected_selection: Vec::new(),
    }
}

fn negative_cost_case() -> CandidateCorpusCase {
    let mut builder = ModelBuilder::new("corpus-candidate-negative-cost");
    add_choice_item(&mut builder, "discount", ["cheap", "base"]);
    builder.add_candidate_cost(
        candidate("discount", "cheap"),
        "discount:cheap",
        1,
        -5,
        "negative cost is a reward-like solver estimate",
    );

    CandidateCorpusCase {
        id: "candidate-selection/negative-cost",
        model: finish(builder),
        expected_status: CpSolveStatus::Optimal,
        expected_soft_score: Some(-5),
        expected_assignments_visited: 2,
        expected_feasible_count: 2,
        expected_selection: vec![("discount", "cheap")],
    }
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

fn finish(builder: ModelBuilder) -> ModelIr {
    let Ok(model) = builder.finish() else {
        panic!("expected corpus candidate model to validate");
    };
    model
}

fn assert_public_selection(
    report: &SolveReport,
    problem: &CandidateSelectionProblem,
    case: &CandidateCorpusCase,
) {
    let Some(SolveAssignment::CandidateSelection(assignment)) = report.assignment.as_ref() else {
        panic!(
            "{} should emit a public candidate-selection assignment",
            case.id
        );
    };
    let check =
        check_candidate_selection_assignment(problem, assignment, format!("{}/public", case.id));
    assert!(
        check.valid,
        "{} public checker failures: {:?}",
        case.id, check.failures
    );
    for (item, expected_candidate) in &case.expected_selection {
        assert_eq!(
            assignment.get(*item),
            Some(&EntityId::from(*expected_candidate)),
            "{}",
            case.id
        );
    }
}
