// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::panic,
    reason = "Contract tests use explicit panic branches for unexpected setup failures."
)]

//! Model lowering contract tests.

use std::collections::BTreeSet;

use constraint_solver_core::{
    CandidateCostSource, CandidateRef, CandidateSelectionBackend as _,
    CandidateSelectionSolveRequest, CandidateTupleCost, ConstraintDecl, CpConstraint,
    CpObjectiveTerm, EntityId, LoweringDiagnosticKind, ModelBuilder, ModelIr,
    SmallCandidateSelectionBackend, ValidatedCandidateModel, VariableDecl,
};

fn candidate(item: &str, candidate: &str) -> CandidateRef {
    CandidateRef::new(item, candidate)
}

#[test]
fn nqueens_ir_lowers_to_existing_cp_shape() {
    let mut builder = ModelBuilder::new("nqueens-4-exact");
    let columns: std::ops::Range<usize> = 0..4;
    let variables = columns
        .map(|column| EntityId::new(format!("queen:{column}:row")))
        .collect::<Vec<_>>();
    for (column, variable) in variables.iter().enumerate() {
        builder
            .add_enumerated_integer(variable.clone(), vec![0, 1, 2, 3])
            .add_minimize_abs(
                variable.clone(),
                [1, 3, 0, 2][column],
                1,
                format!("queen_target:{column}"),
                format!("target row for queen {column}"),
            );
    }
    builder.add_all_different(variables.clone());

    let Ok(model) = builder.finish() else {
        panic!("expected nqueens model to validate");
    };
    let Ok(lowering) = model.lower_to_cp_model() else {
        panic!("expected nqueens model to lower to CP");
    };

    assert_eq!(lowering.model.name, "nqueens-4-exact");
    assert_eq!(lowering.model.variables.len(), 4);
    assert_eq!(lowering.model.constraints.len(), 1);
    assert_eq!(lowering.model.objective_terms.len(), 4);
    assert_eq!(
        lowering.model.constraints[0],
        CpConstraint::AllDifferent { variables }
    );
    assert!(matches!(
        &lowering.model.objective_terms[0],
        CpObjectiveTerm::MinimizeAbs { weight: 1, .. }
    ));
    assert_eq!(lowering.report.variable_count, 4);
}

#[test]
fn diagram_choice_ir_lowers_to_candidate_selection_problem() {
    let mut builder = ModelBuilder::new("diagram-route-label");
    builder
        .add_choice_item("label:a", ["north", "south"])
        .add_choice_item("route:a", ["direct", "detour"])
        .add_exact_one("label:a")
        .add_exact_one("route:a")
        .add_forbidden_pair(
            candidate("label:a", "north"),
            candidate("route:a", "direct"),
        )
        .add_candidate_cost(
            candidate("label:a", "south"),
            "label:preference",
            1,
            2,
            "south label cost",
        )
        .add_candidate_cost(
            candidate("route:a", "detour"),
            "route:detour",
            1,
            -1,
            "negative soft route estimate",
        );
    builder.add_candidate_tuple_cost(
        CandidateTupleCost::builder()
            .candidates([
                candidate("label:a", "south"),
                candidate("route:a", "detour"),
            ])
            .feature("label-route:coherent")
            .weight(1)
            .value(-2)
            .description("coherent label and route surrogate")
            .sources([CandidateCostSource::new("fixture:model-lowering")])
            .build(),
    );

    let Ok(model) = builder.finish() else {
        panic!("expected diagram choice model to validate");
    };
    let Ok(lowering) = model.lower_to_candidate_selection_problem() else {
        panic!("expected diagram choice model to lower to candidate selection");
    };

    assert_eq!(lowering.problem.items.len(), 2);
    assert_eq!(lowering.problem.conflicts.len(), 1);
    assert_eq!(lowering.problem.costs.len(), 2);
    assert_eq!(lowering.problem.tuple_costs.len(), 1);
    let Ok(()) = lowering.problem.validate() else {
        panic!("expected lowered candidate-selection problem to validate");
    };
    let validated = ValidatedCandidateModel::new(&lowering.problem)
        .expect("lowered candidate-selection model validates");
    let request = CandidateSelectionSolveRequest::builder()
        .model(validated)
        .budget(constraint_solver_core::CpSolveBudget::assignment_limit(16))
        .build();
    let report = SmallCandidateSelectionBackend
        .solve_request(request)
        .into_report();
    assert!(report.assignment().is_some());
    assert_eq!(lowering.report.item_count, 2);
    assert_eq!(lowering.report.tuple_cost_count, 1);
}

#[test]
fn invalid_model_reports_invalid_lowering_diagnostics() {
    let mut model = ModelIr::new("invalid-lowering");
    model
        .variables
        .push(VariableDecl::enumerated_integer("empty", Vec::new()));

    let Err(error) = model.lower_to_cp_model() else {
        panic!("expected invalid model to fail lowering");
    };
    assert!(error.diagnostics.iter().any(|diagnostic| {
        diagnostic.kind == LoweringDiagnosticKind::InvalidModel
            && diagnostic.entity_ids.contains(&EntityId::from("empty"))
    }));
}

#[test]
fn unsupported_mixed_models_fail_closed_for_both_targets() {
    let mut builder = ModelBuilder::new("mixed");
    builder
        .add_bounded_integer("x", 0, 1)
        .add_choice_item("label", ["left", "right"])
        .add_exact_one("label")
        .add_minimize_abs("x", 0, 1, "distance:x", "x distance")
        .add_candidate_cost(candidate("label", "left"), "label:left", 1, 1, "left cost");

    let Ok(model) = builder.finish() else {
        panic!("expected mixed model to validate before target lowering");
    };
    let Err(cp_error) = model.lower_to_cp_model() else {
        panic!("expected mixed model to fail CP lowering");
    };
    let Err(candidate_error) = model.lower_to_candidate_selection_problem() else {
        panic!("expected mixed model to fail candidate lowering");
    };
    let cp_kinds = cp_error
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.kind.clone())
        .collect::<BTreeSet<_>>();
    let candidate_kinds = candidate_error
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.kind.clone())
        .collect::<BTreeSet<_>>();

    assert!(cp_kinds.contains(&LoweringDiagnosticKind::UnsupportedMixedModel));
    assert!(candidate_kinds.contains(&LoweringDiagnosticKind::UnsupportedMixedModel));
}

#[test]
fn unsupported_feature_lowering_does_not_drop_constraints() {
    let mut builder = ModelBuilder::new("unsupported-candidate-constraint");
    builder
        .add_choice_item("label", ["left", "right"])
        .add_exact_one("label")
        .add_constraint(ConstraintDecl::all_different(Vec::new()));

    let Ok(model) = builder.finish() else {
        panic!("expected unsupported-feature model to validate before lowering");
    };
    let Err(error) = model.lower_to_candidate_selection_problem() else {
        panic!("expected unsupported all-different constraint to fail candidate lowering");
    };
    assert!(error.diagnostics.iter().any(|diagnostic| {
        diagnostic.kind == LoweringDiagnosticKind::UnsupportedFeature
            && diagnostic.message.contains("all-different")
    }));
}

#[test]
fn bounded_domain_too_large_fails_closed() {
    let mut builder = ModelBuilder::new("huge-domain");
    builder.add_bounded_integer("x", 0, 100_000);

    let Ok(model) = builder.finish() else {
        panic!("expected huge-domain model to validate");
    };
    let Err(error) = model.lower_to_cp_model() else {
        panic!("expected huge-domain model to fail CP lowering");
    };

    assert!(error.diagnostics.iter().any(|diagnostic| {
        diagnostic.kind == LoweringDiagnosticKind::UnsafeDomainMaterialization
    }));
}
