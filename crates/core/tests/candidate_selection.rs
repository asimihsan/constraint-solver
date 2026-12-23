// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::expect_used,
    reason = "candidate integration fixtures fail loudly when static model construction is invalid"
)]

//! Candidate-selection API contract tests.

use constraint_solver_core::{
    CandidateConflict, CandidateCost, CandidateRef, CandidateSelectionCandidate,
    CandidateSelectionItem, CandidateSelectionProblem, CandidateSelectionReport,
    CandidateSelectionSolveRequest, CandidateSelectionStatus, CpSolveBudget, EntityId,
    SmallCandidateSelectionBackend, ValidatedCandidateModel,
    candidate_selection::backend_index::{CandidateSelectionIndex, CandidateSelectionIndexStats},
};

fn solve_candidate(
    backend: &impl constraint_solver_core::CandidateSelectionBackend,
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
) -> CandidateSelectionReport {
    backend
        .solve_request(
            CandidateSelectionSolveRequest::builder()
                .model(ValidatedCandidateModel::new(problem).expect("valid candidate model"))
                .budget(budget)
                .build(),
        )
        .into_report()
}

fn candidate(id: &str) -> CandidateSelectionCandidate {
    CandidateSelectionCandidate::new(id)
}

fn item(id: &str, candidates: Vec<CandidateSelectionCandidate>) -> CandidateSelectionItem {
    CandidateSelectionItem::new(id, candidates)
}

fn reference(item: &str, candidate: &str) -> CandidateRef {
    CandidateRef::new(item, candidate)
}

#[test]
fn candidate_selection_index_round_trips_public_ids_and_scores_like_problem() {
    let problem = CandidateSelectionProblem::new("indexed-round-trip")
        .with_item(item("a", vec![candidate("x"), candidate("y")]))
        .with_item(item("b", vec![candidate("x"), candidate("y")]))
        .with_conflict(CandidateConflict::new(
            reference("a", "x"),
            reference("b", "x"),
        ))
        .with_cost(CandidateCost::new(
            reference("a", "x"),
            "preference:a:x",
            2,
            -3,
            "a x reward",
        ))
        .with_cost(CandidateCost::new(
            reference("b", "y"),
            "preference:b:y",
            1,
            5,
            "b y cost",
        ));
    let Ok(index) = CandidateSelectionIndex::new(&problem) else {
        panic!("candidate-selection index should validate");
    };
    let Some(a_x) = index.candidate_key(&reference("a", "x")) else {
        panic!("expected a:x candidate key");
    };
    let Some(b_y) = index.candidate_key(&reference("b", "y")) else {
        panic!("expected b:y candidate key");
    };
    let selected = vec![a_x, b_y];

    assert_eq!(
        index.stats(),
        CandidateSelectionIndexStats {
            item_count: 2,
            candidate_count: 4,
            conflict_count: 1,
            cost_count: 2,
            tuple_cost_count: 0,
        }
    );
    assert_eq!(index.item_id(a_x.item()).as_str(), "a");
    assert_eq!(index.candidate_id(a_x).as_str(), "x");
    assert_eq!(index.candidate_ref(a_x), reference("a", "x"));
    assert!(index.conflicts_hold_for_keys(&selected));

    let assignment = index.assignment_from_candidate_keys(&selected);
    assert_eq!(assignment.get("a"), Some(&EntityId::from("x")));
    assert_eq!(assignment.get("b"), Some(&EntityId::from("y")));
    assert_eq!(
        index.score_candidate_keys(&selected),
        problem.score_assignment(&assignment)
    );
    let Ok(score) = index.score_candidate_keys(&selected) else {
        panic!("indexed candidate score should validate");
    };
    assert_eq!(score.values(), [0, -1]);
}

#[test]
fn candidate_selection_index_preserves_public_cost_term_order() {
    let problem = CandidateSelectionProblem::new("indexed-score-term-order")
        .with_item(item("a", vec![candidate("x"), candidate("y")]))
        .with_item(item("b", vec![candidate("x"), candidate("y")]))
        .with_cost(CandidateCost::new(
            reference("b", "y"),
            "preference:b:y",
            1,
            5,
            "b y cost",
        ))
        .with_cost(CandidateCost::new(
            reference("a", "x"),
            "preference:a:x",
            2,
            -3,
            "a x reward",
        ));
    let Ok(index) = CandidateSelectionIndex::new(&problem) else {
        panic!("candidate-selection index should validate");
    };
    let selected = vec![
        index
            .candidate_key(&reference("a", "x"))
            .expect("expected a:x candidate key"),
        index
            .candidate_key(&reference("b", "y"))
            .expect("expected b:y candidate key"),
    ];

    let Ok(score) = index.score_candidate_keys(&selected) else {
        panic!("indexed candidate score should validate");
    };

    let term_keys: Vec<_> = score.terms().iter().map(|term| term.key.as_str()).collect();
    assert_eq!(term_keys, ["preference:b:y", "preference:a:x"]);
    assert_eq!(score.values(), [0, -1]);
}

#[test]
fn candidate_selection_index_reports_large_fixture_shape_without_solving() {
    let item_count = 96;
    let candidates_per_item = 8;
    let problem = large_index_fixture(item_count, candidates_per_item);
    let Ok(index) = CandidateSelectionIndex::new(&problem) else {
        panic!("large candidate-selection index should validate");
    };

    assert_eq!(
        index.stats(),
        CandidateSelectionIndexStats {
            item_count,
            candidate_count: item_count * candidates_per_item,
            conflict_count: item_count.saturating_sub(1),
            cost_count: item_count * candidates_per_item,
            tuple_cost_count: 0,
        }
    );
    let Some(first) = index.candidate_key(&reference("item:000", "candidate:00")) else {
        panic!("expected first candidate key");
    };
    let Some(last) = index.candidate_key(&reference("item:095", "candidate:07")) else {
        panic!("expected last candidate key");
    };
    assert_eq!(first.item().ordinal(), 0);
    assert_eq!(last.item().ordinal(), 95);
    assert_eq!(last.ordinal(), 7);
}

#[test]
fn candidate_selection_rejects_invalid_problems() {
    let duplicate_item = CandidateSelectionProblem::new("duplicate-item")
        .with_item(item("a", vec![candidate("one")]))
        .with_item(item("a", vec![candidate("two")]));
    let empty_item = CandidateSelectionProblem::new("empty-item")
        .with_item(CandidateSelectionItem::new("a", Vec::new()));
    let duplicate_candidate = CandidateSelectionProblem::new("duplicate-candidate")
        .with_item(item("a", vec![candidate("one"), candidate("one")]));
    let missing_conflict = CandidateSelectionProblem::new("missing-conflict")
        .with_item(item("a", vec![candidate("one")]))
        .with_conflict(CandidateConflict::new(
            reference("a", "one"),
            reference("missing", "one"),
        ));
    let missing_cost = CandidateSelectionProblem::new("missing-cost")
        .with_item(item("a", vec![candidate("one")]))
        .with_cost(CandidateCost::new(
            reference("missing", "one"),
            "missing-cost",
            1,
            1,
            "missing cost",
        ));
    let negative_cost = CandidateSelectionProblem::new("negative-cost")
        .with_item(item("a", vec![candidate("one")]))
        .with_cost(CandidateCost::new(
            reference("a", "one"),
            "negative-cost",
            -1,
            1,
            "negative cost",
        ));
    for (problem, fragment) in [
        (&duplicate_item, "duplicate item"),
        (&empty_item, "no candidates"),
        (&duplicate_candidate, "duplicate"),
        (&missing_conflict, "missing"),
        (&missing_cost, "missing"),
    ] {
        let error = ValidatedCandidateModel::new(problem).expect_err("invalid model is rejected");
        assert!(error.to_string().contains(fragment));
    }
    let negative_report = solve_candidate(
        &SmallCandidateSelectionBackend,
        &negative_cost,
        CpSolveBudget::assignment_limit(16),
    );
    assert_eq!(negative_report.status(), CandidateSelectionStatus::Optimal);
}

#[test]
fn candidate_selection_finds_lowest_cost_feasible_assignment() {
    let backend = SmallCandidateSelectionBackend;
    let problem = CandidateSelectionProblem::new("tiny-selection")
        .with_item(item("a", vec![candidate("x"), candidate("y")]))
        .with_item(item("b", vec![candidate("x"), candidate("y")]))
        .with_conflict(CandidateConflict::new(
            reference("a", "x"),
            reference("b", "x"),
        ))
        .with_cost(CandidateCost::new(
            reference("a", "x"),
            "preference:a:x",
            1,
            0,
            "a prefers x",
        ))
        .with_cost(CandidateCost::new(
            reference("a", "y"),
            "preference:a:y",
            1,
            5,
            "a avoids y",
        ))
        .with_cost(CandidateCost::new(
            reference("b", "x"),
            "preference:b:x",
            1,
            0,
            "b prefers x",
        ))
        .with_cost(CandidateCost::new(
            reference("b", "y"),
            "preference:b:y",
            1,
            1,
            "b accepts y",
        ));
    let report = solve_candidate(&backend, &problem, CpSolveBudget::assignment_limit(16));
    let Some(assignment) = report.assignment() else {
        panic!("expected a candidate-selection assignment");
    };
    let Some(score) = report.score() else {
        panic!("expected a candidate-selection score");
    };

    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(assignment.get("a"), Some(&EntityId::from("x")));
    assert_eq!(assignment.get("b"), Some(&EntityId::from("y")));
    assert_eq!(score.values(), [0, 1]);
    assert_eq!(score.terms().len(), 2);
    assert_eq!(report.assignments_visited(), Some(4));
}

#[test]
fn candidate_selection_reports_infeasible_and_budget_limited_states() {
    let backend = SmallCandidateSelectionBackend;
    let impossible = CandidateSelectionProblem::new("impossible")
        .with_item(item("a", vec![candidate("x")]))
        .with_item(item("b", vec![candidate("x")]))
        .with_conflict(CandidateConflict::new(
            reference("a", "x"),
            reference("b", "x"),
        ));
    let budgeted_impossible = CandidateSelectionProblem::new("budgeted-impossible")
        .with_item(item("a", vec![candidate("x"), candidate("y")]))
        .with_item(item("b", vec![candidate("x")]))
        .with_conflict(CandidateConflict::new(
            reference("a", "x"),
            reference("b", "x"),
        ));
    let unknown = solve_candidate(
        &backend,
        &budgeted_impossible,
        CpSolveBudget::assignment_limit(1),
    );
    let infeasible = solve_candidate(&backend, &impossible, CpSolveBudget::assignment_limit(16));
    let feasible = solve_candidate(
        &backend,
        &CandidateSelectionProblem::new("budgeted")
            .with_item(item("a", vec![candidate("x"), candidate("y")]))
            .with_item(item("b", vec![candidate("x"), candidate("y")])),
        CpSolveBudget::assignment_limit(1),
    );

    assert_eq!(unknown.status(), CandidateSelectionStatus::Unknown);
    assert_eq!(unknown.assignments_visited(), Some(1));
    assert_eq!(infeasible.status(), CandidateSelectionStatus::Infeasible);
    assert_eq!(feasible.status(), CandidateSelectionStatus::Feasible);
    assert_eq!(feasible.assignments_visited(), Some(1));
}

fn large_index_fixture(item_count: usize, candidates_per_item: usize) -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new("large-index-fixture");
    for item_index in 0..item_count {
        let item_id = format!("item:{item_index:03}");
        let candidates = (0..candidates_per_item)
            .map(|candidate_index| candidate(&format!("candidate:{candidate_index:02}")))
            .collect();
        problem = problem.with_item(item(&item_id, candidates));
        for candidate_index in 0..candidates_per_item {
            let candidate_id = format!("candidate:{candidate_index:02}");
            problem = problem.with_cost(CandidateCost::new(
                reference(&item_id, &candidate_id),
                format!("cost:{item_index:03}:{candidate_index:02}"),
                1,
                i64::try_from(item_index + candidate_index).unwrap_or(0),
                "large fixture cost",
            ));
        }
        if item_index > 0 {
            problem = problem.with_conflict(CandidateConflict::new(
                reference(&format!("item:{:03}", item_index - 1), "candidate:00"),
                reference(&item_id, "candidate:00"),
            ));
        }
    }
    problem
}
