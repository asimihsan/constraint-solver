// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent checker and brute-force oracle contract tests.

use std::num::NonZeroU64;

use constraint_solver_core::{
    BackendEvidence, CandidateConflict, CandidateCost, CandidateRef, CandidateSelectionAssignment,
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionProblem,
    CheckFailureKind, CheckInvariant, CpAssignment, CpConstraint, CpModel, CpObjectiveTerm,
    CpSolveReport, CpSolveStatus, CpVariable, EntityId, FeatureKey,
    check_candidate_selection_assignment, check_cp_assignment,
};

#[path = "support/cp_oracle.rs"]
mod cp_oracle;

use cp_oracle::{CpOracleOptions, check_cp_report_with_oracle, run_cp_oracle};

fn variable(id: &str, domain: impl IntoIterator<Item = i64>) -> CpVariable {
    CpVariable::new(id, domain.into_iter().collect())
}

fn assignment(values: impl IntoIterator<Item = (&'static str, i64)>) -> CpAssignment {
    let mut assignment = CpAssignment::default();
    for (variable, value) in values {
        assignment.insert(EntityId::from(variable), value);
    }
    assignment
}

fn oracle_options(max_assignments: u64) -> Option<CpOracleOptions> {
    NonZeroU64::new(max_assignments).map(CpOracleOptions::assignment_limit)
}

fn equality_model() -> CpModel {
    CpModel::new("checker-equality")
        .with_variable(variable("x", [0, 1]))
        .with_constraint(CpConstraint::EqualsConstant {
            variable: EntityId::from("x"),
            value: 1,
        })
        .with_objective_term(CpObjectiveTerm::MinimizeAbs {
            variable: EntityId::from("x"),
            target: 1,
            weight: 1,
            feature: FeatureKey::from("distance:x"),
        })
}

fn soft_choice_model() -> CpModel {
    CpModel::new("checker-soft-choice")
        .with_variable(variable("x", [0, 1]))
        .with_objective_term(CpObjectiveTerm::MinimizeAbs {
            variable: EntityId::from("x"),
            target: 1,
            weight: 1,
            feature: FeatureKey::from("distance:x"),
        })
}

#[test]
fn cp_checker_accepts_valid_assignment_and_recomputes_score() {
    let report = check_cp_assignment(&equality_model(), &assignment([("x", 1)]), "valid-x");

    assert!(report.valid);
    assert_eq!(
        report.failures,
        Vec::<constraint_solver_core::CheckFailure>::new()
    );
    assert_eq!(
        report
            .score
            .expect("score should be recomputed")
            .score
            .values(),
        [0, 0]
    );
}

#[test]
fn cp_checker_reports_missing_out_of_domain_and_constraint_failures() {
    let model = CpModel::new("checker-invalid")
        .with_variable(variable("x", [0, 1]))
        .with_variable(variable("y", [0, 1]))
        .with_constraint(CpConstraint::NotEqual {
            left: EntityId::from("x"),
            right: EntityId::from("y"),
        });
    let mut bad = assignment([("x", 2), ("z", 0)]);
    bad.insert(EntityId::from("y"), 2);

    let report = check_cp_assignment(&model, &bad, "bad-cp");

    assert!(!report.valid);
    assert!(
        report
            .failures
            .iter()
            .any(|failure| failure.kind == CheckFailureKind::InvalidAssignedValue)
    );
    assert!(
        report
            .failures
            .iter()
            .any(|failure| failure.kind == CheckFailureKind::UnknownAssignmentEntity)
    );
    assert!(
        report
            .failures
            .iter()
            .any(|failure| failure.invariant == CheckInvariant::NotEqual)
    );
    assert_eq!(report.score, None);
}

#[test]
fn cp_checker_reports_missing_assignments_without_score() {
    let model = CpModel::new("checker-missing")
        .with_variable(variable("x", [0, 1]))
        .with_variable(variable("y", [0, 1]));

    let report = check_cp_assignment(&model, &assignment([("x", 1)]), "missing-cp");

    assert!(!report.valid);
    assert!(
        report
            .failures
            .iter()
            .any(|failure| failure.kind == CheckFailureKind::MissingAssignment)
    );
    assert_eq!(report.score, None);
}

#[test]
fn cp_checker_reports_invalid_model_from_public_validator() {
    let model = CpModel::new("checker-invalid-model")
        .with_variable(variable("x", [0, 1]))
        .with_objective_term(CpObjectiveTerm::MinimizeAbs {
            variable: EntityId::from("missing"),
            target: 1,
            weight: 1,
            feature: FeatureKey::from("distance:missing"),
        });

    let report = check_cp_assignment(&model, &assignment([("x", 1)]), "invalid-model");

    assert!(!report.valid);
    assert!(report.failures.iter().any(|failure| {
        failure.kind == CheckFailureKind::InvalidProblem
            && failure.invariant == CheckInvariant::ProblemValid
    }));
    assert_eq!(report.score, None);
}

#[test]
fn candidate_checker_accepts_valid_selection_and_recomputes_score() {
    let problem = two_item_candidate_problem();
    let mut selection = CandidateSelectionAssignment::default();
    selection.insert(EntityId::from("left"), EntityId::from("a"));
    selection.insert(EntityId::from("right"), EntityId::from("b"));

    let report = check_candidate_selection_assignment(&problem, &selection, "valid-selection");

    assert!(report.valid);
    assert_eq!(
        report
            .score
            .expect("score should be recomputed")
            .score
            .values(),
        [0, 3]
    );
}

#[test]
fn candidate_checker_reports_missing_unknown_and_conflicting_choices() {
    let problem = two_item_candidate_problem();
    let mut selection = CandidateSelectionAssignment::default();
    selection.insert(EntityId::from("left"), EntityId::from("a"));
    selection.insert(EntityId::from("right"), EntityId::from("a"));
    selection.insert(EntityId::from("extra"), EntityId::from("a"));

    let report = check_candidate_selection_assignment(&problem, &selection, "bad-selection");

    assert!(!report.valid);
    assert!(
        report
            .failures
            .iter()
            .any(|failure| failure.kind == CheckFailureKind::UnknownAssignmentEntity)
    );
    assert!(
        report
            .failures
            .iter()
            .any(|failure| failure.invariant == CheckInvariant::CandidateConflict)
    );
    assert_eq!(report.score, None);
}

#[test]
fn candidate_checker_reports_missing_assignments_without_score() {
    let problem = two_item_candidate_problem();
    let mut selection = CandidateSelectionAssignment::default();
    selection.insert(EntityId::from("left"), EntityId::from("a"));

    let report = check_candidate_selection_assignment(&problem, &selection, "missing-selection");

    assert!(!report.valid);
    assert!(
        report
            .failures
            .iter()
            .any(|failure| failure.kind == CheckFailureKind::MissingAssignment)
    );
    assert_eq!(report.score, None);
}

#[test]
fn candidate_checker_reports_invalid_problem_from_public_validator() {
    let problem = CandidateSelectionProblem::new("checker-invalid-candidate-problem")
        .with_item(CandidateSelectionItem::new(
            "left",
            vec![CandidateSelectionCandidate::new("a")],
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new("missing", "a"),
            "missing:a",
            1,
            3,
            "missing item cost",
        ));
    let mut selection = CandidateSelectionAssignment::default();
    selection.insert(EntityId::from("left"), EntityId::from("a"));

    let report = check_candidate_selection_assignment(&problem, &selection, "invalid-problem");

    assert!(!report.valid);
    assert!(report.failures.iter().any(|failure| {
        failure.kind == CheckFailureKind::InvalidProblem
            && failure.invariant == CheckInvariant::ProblemValid
    }));
    assert_eq!(report.score, None);
}

#[test]
fn candidate_checker_keeps_assignment_shape_evidence_for_invalid_problem() {
    let problem = CandidateSelectionProblem::new("checker-invalid-missing-selection")
        .with_item(CandidateSelectionItem::new(
            "left",
            vec![CandidateSelectionCandidate::new("a")],
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new("missing", "a"),
            "missing:a",
            1,
            3,
            "missing item cost",
        ));
    let selection = CandidateSelectionAssignment::default();

    let report = check_candidate_selection_assignment(&problem, &selection, "invalid-missing");

    assert!(!report.valid);
    assert!(report.failures.iter().any(|failure| {
        failure.kind == CheckFailureKind::InvalidProblem
            && failure.invariant == CheckInvariant::ProblemValid
    }));
    assert!(report.failures.iter().any(|failure| {
        failure.kind == CheckFailureKind::MissingAssignment
            && failure.invariant == CheckInvariant::CompleteAssignment
    }));
    assert_eq!(report.score, None);
}

#[test]
fn cp_oracle_reports_optimal_feasible_not_proven_and_infeasible() {
    let optimal = run_cp_oracle(
        &equality_model(),
        oracle_options(4).expect("positive oracle assignment limit"),
    );
    assert_eq!(*optimal.status(), CpSolveStatus::Optimal);
    assert_eq!(optimal.score().expect("optimal score").values(), [0, 0]);
    assert_eq!(optimal.assignments_visited(), 2);
    assert_eq!(optimal.feasible_count(), 1);

    let feasible_not_proven = run_cp_oracle(
        &CpModel::new("checker-budgeted")
            .with_variable(variable("x", [0, 1]))
            .with_objective_term(CpObjectiveTerm::MinimizeAbs {
                variable: EntityId::from("x"),
                target: 1,
                weight: 1,
                feature: FeatureKey::from("distance:x"),
            }),
        oracle_options(1).expect("positive oracle assignment limit"),
    );
    assert_eq!(*feasible_not_proven.status(), CpSolveStatus::Feasible);
    assert_eq!(feasible_not_proven.feasible_count(), 1);

    let infeasible = run_cp_oracle(
        &CpModel::new("checker-infeasible")
            .with_variable(variable("x", [0]))
            .with_constraint(CpConstraint::EqualsConstant {
                variable: EntityId::from("x"),
                value: 1,
            }),
        oracle_options(4).expect("positive oracle assignment limit"),
    );
    assert_eq!(*infeasible.status(), CpSolveStatus::Infeasible);
    assert_eq!(infeasible.feasible_count(), 0);
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "test assertions intentionally panic while score construction propagates errors"
)]
fn cp_oracle_comparison_catches_false_feasible_optimal_and_infeasible_claims()
-> Result<(), Box<dyn std::error::Error>> {
    let model = equality_model();
    let false_feasible_assignment = assignment([("x", 0)]);
    let false_feasible = report(
        "checker-equality",
        FixtureReport::Feasible {
            score: model
                .score_assignment(&false_feasible_assignment)?
                .evaluated(constraint_solver_core::EvaluationStatus::ModelFeasible),
            assignment: false_feasible_assignment,
        },
    );
    let false_feasible_check = check_cp_report_with_oracle(
        &model,
        &false_feasible,
        oracle_options(4).expect("positive oracle assignment limit"),
        "bad",
    );
    assert!(!false_feasible_check.valid());
    assert!(
        false_feasible_check
            .assignment_check()
            .is_some_and(|check| !check.valid)
    );

    let soft_model = soft_choice_model();
    let false_optimal_assignment = assignment([("x", 0)]);
    let false_optimal = report(
        "checker-soft-choice",
        FixtureReport::Optimal {
            score: soft_model
                .score_assignment(&false_optimal_assignment)?
                .evaluated(constraint_solver_core::EvaluationStatus::ModelFeasible),
            assignment: false_optimal_assignment,
        },
    );
    let false_optimal_check = check_cp_report_with_oracle(
        &soft_model,
        &false_optimal,
        oracle_options(4).expect("positive oracle assignment limit"),
        "bad",
    );
    assert!(!false_optimal_check.valid());
    assert_eq!(*false_optimal_check.oracle_status(), CpSolveStatus::Optimal);
    assert!(
        false_optimal_check
            .assignment_check()
            .is_some_and(|check| check.valid)
    );
    assert!(
        false_optimal_check
            .failures()
            .iter()
            .any(|failure| failure.kind == CheckFailureKind::FalseStatusClaim)
    );

    let false_infeasible = report("checker-equality", FixtureReport::Infeasible);
    let false_infeasible_check = check_cp_report_with_oracle(
        &model,
        &false_infeasible,
        oracle_options(4).expect("positive oracle assignment limit"),
        "bad",
    );
    assert!(!false_infeasible_check.valid());
    assert!(
        false_infeasible_check
            .failures()
            .iter()
            .any(|failure| failure.kind == CheckFailureKind::FalseStatusClaim)
    );
    Ok(())
}

#[test]
fn cp_oracle_comparison_reports_shape_mismatches() {
    let model = equality_model();
    let mismatched_model = report("wrong-model", FixtureReport::Infeasible);
    let mismatched_model_check = check_cp_report_with_oracle(
        &model,
        &mismatched_model,
        oracle_options(4).expect("positive oracle assignment limit"),
        "bad-shape",
    );
    assert!(!mismatched_model_check.valid());
    assert!(
        mismatched_model_check
            .failures()
            .iter()
            .any(|failure| failure.invariant == CheckInvariant::OracleStatus)
    );
}

fn two_item_candidate_problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("two-item-candidates")
        .with_item(CandidateSelectionItem::new(
            "left",
            vec![
                CandidateSelectionCandidate::new("a"),
                CandidateSelectionCandidate::new("b"),
            ],
        ))
        .with_item(CandidateSelectionItem::new(
            "right",
            vec![
                CandidateSelectionCandidate::new("a"),
                CandidateSelectionCandidate::new("b"),
            ],
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("left", "a"),
            CandidateRef::new("right", "a"),
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new("right", "b"),
            "right:b",
            1,
            3,
            "right b cost",
        ))
}

enum FixtureReport {
    Optimal {
        assignment: CpAssignment,
        score: constraint_solver_core::EvaluatedScore,
    },
    Feasible {
        assignment: CpAssignment,
        score: constraint_solver_core::EvaluatedScore,
    },
    Infeasible,
}

fn report(model: &str, terminal: FixtureReport) -> CpSolveReport {
    let backend = constraint_solver_core::BackendSlot::new(30);
    match terminal {
        FixtureReport::Optimal { assignment, score } => CpSolveReport::optimal(
            model,
            backend,
            assignment,
            score,
            Some(1),
            Vec::<BackendEvidence>::new(),
        ),
        FixtureReport::Feasible { assignment, score } => CpSolveReport::feasible(
            model,
            backend,
            assignment,
            score,
            Some(1),
            Vec::<BackendEvidence>::new(),
        ),
        FixtureReport::Infeasible => {
            CpSolveReport::infeasible(model, backend, Some(1), Vec::<BackendEvidence>::new())
        }
    }
}
