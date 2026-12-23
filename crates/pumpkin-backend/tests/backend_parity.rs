// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Pumpkin backend parity tests.

use std::time::Duration;

use constraint_solver_core::{
    AdapterLimitation, BackendEncodingKind, BackendEvidence, ConstraintBackend as _,
    ConstraintProblem, CpAssignment, CpConstraint, CpModel, CpObjectiveTerm, CpSolveBudget,
    CpSolveReport, CpSolveStatus, CpVariable, EntityId, FeatureKey, SmallFiniteDomainBackend,
    check_cp_assignment,
};
use constraint_solver_pumpkin_backend::PumpkinBackend;

#[path = "support/candidate_assertions.rs"]
mod candidate_assertions;
#[path = "backend_parity_objective.rs"]
mod objective;
#[path = "../../core/tests/support/randomized_models.rs"]
mod public_randomized_models;
#[path = "support/randomized_models.rs"]
mod randomized_models;

use candidate_assertions::assert_limitation;

const PREMERGE_GENERATED_ASSIGNMENT_CAP: u64 = 64;

#[derive(Clone, Debug, Eq, PartialEq)]
struct CanonicalProblem {
    x: i64,
    y: i64,
    z: i64,
}

impl Default for CanonicalProblem {
    fn default() -> Self {
        Self { x: 0, y: 0, z: 2 }
    }
}

impl CanonicalProblem {
    fn score(&self) -> [i64; 2] {
        let mut hard = 0;
        hard += i64::from(self.x != 1);
        hard += i64::from(self.x == self.y);
        hard += i64::from(self.x == self.y || self.x == self.z || self.y == self.z);
        [hard, (self.y - 2).abs() + 2 * self.z.abs()]
    }
}

impl ConstraintProblem for CanonicalProblem {
    fn cp_model(&self) -> CpModel {
        CpModel::new("canonical-parity")
            .with_variable(CpVariable::new("x", vec![0, 1, 2]))
            .with_variable(CpVariable::new("y", vec![0, 1, 2]))
            .with_variable(CpVariable::new("z", vec![0, 1, 2]))
            .with_constraint(CpConstraint::EqualsConstant {
                variable: EntityId::from("x"),
                value: 1,
            })
            .with_constraint(CpConstraint::NotEqual {
                left: EntityId::from("x"),
                right: EntityId::from("y"),
            })
            .with_constraint(CpConstraint::AllDifferent {
                variables: vec![
                    EntityId::from("x"),
                    EntityId::from("y"),
                    EntityId::from("z"),
                ],
            })
            .with_objective_term(CpObjectiveTerm::MinimizeAbs {
                variable: EntityId::from("y"),
                target: 2,
                weight: 1,
                feature: FeatureKey::from("y_to_two"),
            })
            .with_objective_term(CpObjectiveTerm::MinimizeAbs {
                variable: EntityId::from("z"),
                target: 0,
                weight: 2,
                feature: FeatureKey::from("z_to_zero"),
            })
    }

    fn apply_assignment(&mut self, assignment: &CpAssignment) {
        if let Some(value) = assignment.get("x") {
            self.x = value;
        }
        if let Some(value) = assignment.get("y") {
            self.y = value;
        }
        if let Some(value) = assignment.get("z") {
            self.z = value;
        }
    }
}

#[test]
fn pumpkin_and_small_backend_solve_supported_model_with_same_domain_score() {
    let problem = CanonicalProblem::default();
    let model = problem.cp_model();
    let small = SmallFiniteDomainBackend.solve(&model, CpSolveBudget::unbounded());
    let pumpkin = PumpkinBackend.solve(&model, CpSolveBudget::unbounded());

    assert_optimal_zero_domain_score(problem.clone(), &small);
    assert_optimal_zero_domain_score(problem, &pumpkin);
    assert_eq!(
        small.score(),
        pumpkin.score(),
        "backends should report the same portable score"
    );
    assert_eq!(
        small.assignment(),
        pumpkin.assignment(),
        "canonical model has one optimal assignment"
    );
    assert_eq!(
        small.assignments_visited(),
        Some(27),
        "small backend should report exhaustive assignment visits"
    );
    assert_eq!(
        pumpkin.assignments_visited(),
        None,
        "pumpkin backend should not claim exhaustive assignment visits"
    );
}

#[test]
fn malformed_models_are_unsupported_by_both_backends() {
    let duplicate_variable = CpModel::new("duplicate-variable")
        .with_variable(CpVariable::new("x", vec![0]))
        .with_variable(CpVariable::new("x", vec![1]));
    let empty_domain = CpModel::new("empty-domain").with_variable(CpVariable::new("x", Vec::new()));
    let missing_constraint = CpModel::new("missing-constraint")
        .with_variable(CpVariable::new("x", vec![0]))
        .with_constraint(CpConstraint::NotEqual {
            left: EntityId::from("x"),
            right: EntityId::from("missing"),
        });
    let missing_objective = CpModel::new("missing-objective")
        .with_variable(CpVariable::new("x", vec![0]))
        .with_objective_term(CpObjectiveTerm::MinimizeAbs {
            variable: EntityId::from("missing"),
            target: 0,
            weight: 1,
            feature: FeatureKey::from("missing-objective"),
        });
    let negative_weight = CpModel::new("negative-weight")
        .with_variable(CpVariable::new("x", vec![0]))
        .with_objective_term(CpObjectiveTerm::MinimizeAbs {
            variable: EntityId::from("x"),
            target: 0,
            weight: -1,
            feature: FeatureKey::from("negative-weight"),
        });

    for model in [
        duplicate_variable,
        empty_domain,
        missing_constraint,
        missing_objective,
        negative_weight,
    ] {
        assert_unsupported(SmallFiniteDomainBackend.solve(&model, CpSolveBudget::unbounded()));
        assert_unsupported(PumpkinBackend.solve(&model, CpSolveBudget::unbounded()));
    }
}

#[test]
fn valid_infeasible_models_are_infeasible_for_both_backends() {
    let impossible_constant = CpModel::new("impossible-constant")
        .with_variable(CpVariable::new("x", vec![0]))
        .with_constraint(CpConstraint::EqualsConstant {
            variable: EntityId::from("x"),
            value: 1,
        });

    assert_infeasible(
        SmallFiniteDomainBackend.solve(&impossible_constant, CpSolveBudget::unbounded()),
    );
    assert_infeasible(PumpkinBackend.solve(&impossible_constant, CpSolveBudget::unbounded()));
}

#[test]
fn unsupported_budget_and_range_cases_fail_closed() {
    let model = CanonicalProblem::default().cp_model();
    assert_unsupported(
        SmallFiniteDomainBackend.solve(&model, CpSolveBudget::time_limit(Duration::from_millis(1))),
    );
    assert_unsupported(PumpkinBackend.solve(&model, CpSolveBudget::assignment_limit(1)));
}

#[test]
fn dense_value_codes_decode_large_public_domains() {
    let out_of_range = CpModel::new("out-of-range")
        .with_variable(CpVariable::new("x", vec![i64::from(i32::MAX) + 1]));
    let out_of_range_report = PumpkinBackend.solve(&out_of_range, CpSolveBudget::unbounded());
    assert_dense_optimal_value(&out_of_range_report, "x", i64::from(i32::MAX) + 1);

    let wide_sparse_domain = CpModel::new("wide-sparse-domain").with_variable(CpVariable::new(
        "x",
        vec![i64::from(i32::MIN), i64::from(i32::MAX)],
    ));
    let wide_report = PumpkinBackend.solve(&wide_sparse_domain, CpSolveBudget::unbounded());
    assert_eq!(wide_report.status(), CpSolveStatus::Optimal);
    assert!(wide_report.evidence().iter().any(|entry| *entry
        == BackendEvidence::EncodingKind {
            backend: constraint_solver_core::BackendSlot::new(1),
            kind: BackendEncodingKind::DenseValueCodes,
        }));
    let Some(assignment) = wide_report.assignment() else {
        panic!("expected dense assignment");
    };
    assert!(matches!(
        assignment.get("x"),
        Some(value) if [i64::from(i32::MIN), i64::from(i32::MAX)].contains(&value)
    ));
}

#[test]
fn dense_value_codes_preserve_public_equality_semantics() {
    let public_value = i64::from(i32::MAX) + 10;
    let not_equal = CpModel::new("dense-not-equal")
        .with_variable(CpVariable::new("x", vec![public_value, public_value + 10]))
        .with_variable(CpVariable::new("y", vec![public_value - 5, public_value]))
        .with_constraint(CpConstraint::EqualsConstant {
            variable: EntityId::from("x"),
            value: public_value,
        })
        .with_constraint(CpConstraint::EqualsConstant {
            variable: EntityId::from("y"),
            value: public_value,
        })
        .with_constraint(CpConstraint::NotEqual {
            left: EntityId::from("x"),
            right: EntityId::from("y"),
        });
    assert_infeasible(PumpkinBackend.solve(&not_equal, CpSolveBudget::unbounded()));

    let all_different = CpModel::new("dense-all-different")
        .with_variable(CpVariable::new("x", vec![public_value, public_value + 10]))
        .with_variable(CpVariable::new("y", vec![public_value - 5, public_value]))
        .with_constraint(CpConstraint::EqualsConstant {
            variable: EntityId::from("x"),
            value: public_value,
        })
        .with_constraint(CpConstraint::EqualsConstant {
            variable: EntityId::from("y"),
            value: public_value,
        })
        .with_constraint(CpConstraint::AllDifferent {
            variables: vec![EntityId::from("x"), EntityId::from("y")],
        });
    assert_infeasible(PumpkinBackend.solve(&all_different, CpSolveBudget::unbounded()));
}

#[test]
fn dense_value_code_objectives_fail_closed_until_table_costs_exist() {
    let public_value = i64::from(i32::MAX) + 10;
    let model = CpModel::new("dense-objective")
        .with_variable(CpVariable::new("x", vec![public_value, public_value + 10]))
        .with_objective_term(CpObjectiveTerm::MinimizeAbs {
            variable: EntityId::from("x"),
            target: public_value,
            weight: 1,
            feature: FeatureKey::from("dense-objective"),
        });
    let report = PumpkinBackend.solve(&model, CpSolveBudget::unbounded());
    let CpSolveStatus::Unsupported { reason } = report.status() else {
        panic!("expected dense objective to be unsupported");
    };
    assert!(reason.contains("dense value-code objective"));
}

#[test]
fn pumpkin_matches_small_backend_on_generated_supported_models() {
    for case in public_randomized_models::generated_cp_cases() {
        let label = case.metadata.label();
        assert!(
            case.assignment_limit <= PREMERGE_GENERATED_ASSIGNMENT_CAP,
            "{label} exceeds the pre-merge randomized search cap"
        );
        let Ok(lowering) = case.model.lower_to_cp_model() else {
            panic!("{label} should lower through public ModelIr to finite-domain CP");
        };
        let model = &lowering.model;
        let budget = CpSolveBudget::unbounded();
        let support = PumpkinBackend.support_report(model, budget);
        assert!(
            support.supported,
            "{label} should be supported: {support:?}"
        );

        let small = SmallFiniteDomainBackend.solve(model, budget);
        let pumpkin = PumpkinBackend.solve(model, budget);

        assert_eq!(pumpkin.status(), small.status(), "{label}");
        assert_same_aggregate_score(&pumpkin, &small, &label);
        assert_valid_cp_report(model, &small, &label);
        assert_valid_cp_report(model, &pumpkin, &label);
    }
}

fn assert_same_aggregate_score(left: &CpSolveReport, right: &CpSolveReport, label: &str) {
    assert_eq!(
        left.score().map(|score| score.score.values()),
        right.score().map(|score| score.score.values()),
        "{label}"
    );
}

#[test]
fn generated_dense_objective_models_stop_at_capability_boundary() {
    let case = randomized_models::dense_objective_unsupported_case(431);
    let label = case.metadata.label();
    let support = PumpkinBackend.support_report(&case.model, CpSolveBudget::unbounded());
    assert_limitation(
        &support,
        AdapterLimitation::PumpkinDenseValueCodeObjectiveEncoding,
        &label,
    );

    let report = PumpkinBackend.solve(&case.model, CpSolveBudget::unbounded());
    assert_unsupported(report);

    let small_support =
        SmallFiniteDomainBackend.support_report(&case.model, CpSolveBudget::unbounded());
    assert!(
        small_support.supported,
        "{label} should remain portable to the small backend: {small_support:?}"
    );
}

fn assert_optimal_zero_domain_score(mut problem: CanonicalProblem, report: &CpSolveReport) {
    assert_eq!(
        report.status(),
        CpSolveStatus::Optimal,
        "backend {} should prove optimality",
        report.backend()
    );
    let Some(assignment) = report.assignment() else {
        assert!(
            report.assignment().is_some(),
            "expected assignment from backend {}",
            report.backend()
        );
        return;
    };
    problem.apply_assignment(assignment);
    let score = problem.score();
    assert_eq!(
        score[0],
        0,
        "backend {} assignment should satisfy hard constraints",
        report.backend()
    );
    assert_eq!(
        score[1],
        0,
        "backend {} assignment should reach zero soft score",
        report.backend()
    );
}

fn assert_valid_cp_report(model: &CpModel, report: &CpSolveReport, label: &str) {
    match &report.status() {
        CpSolveStatus::Optimal | CpSolveStatus::Feasible => {
            let Some(assignment) = report.assignment() else {
                assert!(
                    report.assignment().is_some(),
                    "{label} should include an assignment from {}",
                    report.backend()
                );
                return;
            };
            let check = check_cp_assignment(model, assignment, label);
            assert!(
                check.valid,
                "{label} checker failures from {}: {:?}",
                report.backend(),
                check.failures
            );
            assert_eq!(
                check.score.as_ref(),
                report.score(),
                "{label} {} score should match independent checker",
                report.backend()
            );
        }
        CpSolveStatus::Infeasible | CpSolveStatus::Unknown | CpSolveStatus::Unsupported { .. } => {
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

fn assert_unsupported(report: CpSolveReport) {
    let backend = report.backend();
    let CpSolveStatus::Unsupported { reason } = &report.status() else {
        assert!(
            matches!(&report.status(), CpSolveStatus::Unsupported { .. }),
            "expected unsupported report from backend {backend}"
        );
        return;
    };
    assert!(
        !reason.is_empty(),
        "unsupported report from backend {backend} should include a reason"
    );
    assert_eq!(
        report.assignment(),
        None,
        "unsupported report from backend {backend} should not include assignment"
    );
    assert_eq!(
        report.score(),
        None,
        "unsupported report from backend {backend} should not include score"
    );
}

fn assert_dense_optimal_value(report: &CpSolveReport, variable: &str, expected: i64) {
    assert_eq!(
        report.status(),
        CpSolveStatus::Optimal,
        "dense value-code solve should prove optimal"
    );
    assert!(
        report.evidence().iter().any(|entry| *entry
            == BackendEvidence::EncodingKind {
                backend: constraint_solver_core::BackendSlot::new(1),
                kind: BackendEncodingKind::DenseValueCodes,
            }),
        "dense value-code solve should report dense encoding evidence"
    );
    assert_eq!(
        report
            .assignment()
            .and_then(|assignment| assignment.get(variable)),
        Some(expected),
        "dense value-code assignment should decode solver code back to the public value"
    );
}

fn assert_infeasible(report: CpSolveReport) {
    let backend = report.backend();
    assert_eq!(
        report.status(),
        CpSolveStatus::Infeasible,
        "backend {backend} should report valid impossible models as infeasible"
    );
    assert_eq!(
        report.assignment(),
        None,
        "infeasible report from backend {backend} should not include assignment"
    );
    assert_eq!(
        report.score(),
        None,
        "infeasible report from backend {backend} should not include score"
    );
}
