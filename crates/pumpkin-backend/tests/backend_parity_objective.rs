// Copyright 2025 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Objective-bound conformance tests split from the backend parity module.

use constraint_solver_core::{
    BackendEvidence, ConstraintBackend as _, CpModel, CpObjectiveTerm, CpSolveBudget,
    CpSolveStatus, CpVariable, EntityId, FeatureKey,
};
use constraint_solver_pumpkin_backend::PumpkinBackend;

/// Builds a model whose exact objective bound overflows `i32`.
fn over_range_objective_model() -> CpModel {
    CpModel::new("over-range-objective")
        .with_variable(CpVariable::new("x", (0..=1_000).collect::<Vec<_>>()))
        .with_variable(CpVariable::new("y", (0..=1_000).collect::<Vec<_>>()))
        .with_objective_term(CpObjectiveTerm::MinimizeAbs {
            variable: EntityId::from("x"),
            target: 0,
            weight: 12_000_000,
            feature: FeatureKey::from("x_ppm"),
        })
        .with_objective_term(CpObjectiveTerm::MinimizeAbs {
            variable: EntityId::from("y"),
            target: 0,
            weight: 12_000_000,
            feature: FeatureKey::from("y_ppm"),
        })
}

#[test]
fn an_over_range_objective_is_quantized_rather_than_refused() {
    let model = over_range_objective_model();
    let backend = PumpkinBackend;
    let report = backend.solve(&model, CpSolveBudget::unbounded());
    assert!(
        matches!(
            report.status(),
            CpSolveStatus::Optimal | CpSolveStatus::Feasible
        ),
        "an over-range objective must still solve: {report:#?}"
    );
    let quantization = report
        .evidence()
        .iter()
        .find_map(BackendEvidence::objective_weight_quantization)
        .expect("quantization must be declared as evidence, never applied silently");
    assert!(quantization.0 > 1, "{quantization:?}");
    assert!(quantization.1 > 0, "a quantized objective has real error");
}

#[test]
fn quantized_objective_still_finds_the_true_optimum() {
    let backend = PumpkinBackend;
    let report = backend.solve(&over_range_objective_model(), CpSolveBudget::unbounded());
    let assignment = report
        .assignment()
        .expect("a solved model yields an assignment");
    assert_eq!(assignment.get("x"), Some(0));
    assert_eq!(assignment.get("y"), Some(0));
}

#[test]
fn an_in_range_objective_declares_no_quantization() {
    let model = CpModel::new("in-range-objective")
        .with_variable(CpVariable::new("x", (0..=10).collect::<Vec<_>>()))
        .with_objective_term(CpObjectiveTerm::MinimizeAbs {
            variable: EntityId::from("x"),
            target: 3,
            weight: 2,
            feature: FeatureKey::from("x_small"),
        });
    let report = PumpkinBackend.solve(&model, CpSolveBudget::unbounded());
    assert!(
        !report.evidence().iter().any(|evidence| matches!(
            evidence,
            BackendEvidence::ObjectiveWeightQuantization { .. }
        )),
        "{:#?}",
        report.evidence()
    );
}
