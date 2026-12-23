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

//! Model-first solve workflow tests.

use constraint_solver_core::{
    BackendEvidence, BackendTarget, CandidateRef, CapabilityIssueKind, CpSolveBudget,
    CpSolveStatus, EntityId, LoweringDiagnosticKind, LoweringEvidence, LoweringTarget,
    ModelBuilder, ModelIr, SmallCandidateSelectionBackend, SmallFiniteDomainBackend,
    SolveAssignment, SolveBackendReport, SolveEvidence, SolveEvidenceLevel, SolveLoweringReport,
    SolveReport, SolveRequest, check_candidate_selection_assignment, check_cp_assignment,
};

fn candidate(item: &str, candidate: &str) -> CandidateRef {
    CandidateRef::new(item, candidate)
}

#[test]
fn nqueens_style_model_runs_complete_exact_workflow() {
    let mut builder = ModelBuilder::new("nqueens-4-workflow");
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

    let report = SolveRequest::exact_cp(&model, &SmallFiniteDomainBackend)
        .with_evidence_level(SolveEvidenceLevel::Full)
        .solve();

    assert_eq!(report.target, BackendTarget::FiniteDomainCp);
    assert_eq!(
        report.validation_diagnostics,
        Vec::<constraint_solver_core::ModelDiagnostic>::new()
    );
    assert!(report.support_report.supported);
    assert_eq!(report.status, CpSolveStatus::Optimal);
    assert!(matches!(
        report.lowering_report,
        SolveLoweringReport::ExactCp(_)
    ));
    assert!(matches!(
        report.backend_report,
        Some(SolveBackendReport::ExactCp(_))
    ));
    assert_exact_backend_assignment_checked(&model, &report, "nqueens-workflow-backend");
    let Some(SolveAssignment::ExactCp(assignment)) = report.assignment.as_ref() else {
        panic!("expected exact CP assignment");
    };
    for (column, variable) in variables.iter().enumerate() {
        assert_eq!(assignment.get(variable), Some([1, 3, 0, 2][column]));
    }
    assert!(report.evidence.contains(&SolveEvidence::Lowering {
        evidence: LoweringEvidence::Lowered {
            target: LoweringTarget::FiniteDomainCp,
        },
    }));
}

#[test]
fn exact_workflow_returns_public_output_assignment() {
    let mut builder = ModelBuilder::new("public-exact-output");
    builder
        .add_bounded_integer("x_internal", 0, 1)
        .add_equals_constant("x_internal", 1)
        .add_output("x", "x_internal");
    let Ok(model) = builder.finish() else {
        panic!("expected exact model with output alias to validate");
    };

    let report = SolveRequest::exact_cp(&model, &SmallFiniteDomainBackend).solve();

    assert_exact_backend_assignment_checked(&model, &report, "public-exact-backend");
    let Some(SolveAssignment::ExactCp(assignment)) = report.assignment.as_ref() else {
        panic!("expected exact CP assignment");
    };
    assert_eq!(assignment.get("x"), Some(1));
    assert_eq!(assignment.get("x_internal"), None);
    let Some(SolveBackendReport::ExactCp(backend_report)) = report.backend_report.as_ref() else {
        panic!("expected exact backend report");
    };
    let Some(backend_assignment) = backend_report.assignment() else {
        panic!("expected raw backend assignment");
    };
    assert_eq!(backend_assignment.get("x_internal"), Some(1));
}

#[test]
fn diagram_choice_model_runs_complete_candidate_workflow() {
    let mut builder = ModelBuilder::new("diagram-route-label-workflow");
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
            "negative route estimate",
        );
    let Ok(model) = builder.finish() else {
        panic!("expected diagram model to validate");
    };

    let report = SolveRequest::candidate_selection(&model, &SmallCandidateSelectionBackend)
        .with_budget(CpSolveBudget::assignment_limit(16))
        .with_evidence_level(SolveEvidenceLevel::Full)
        .solve();

    assert_eq!(report.target, BackendTarget::CandidateSelection);
    assert!(report.support_report.supported);
    assert_eq!(report.status, CpSolveStatus::Optimal);
    assert!(matches!(
        report.lowering_report,
        SolveLoweringReport::CandidateSelection(_)
    ));
    assert!(matches!(
        report.backend_report,
        Some(SolveBackendReport::CandidateSelection(_))
    ));
    assert_candidate_backend_assignment_checked(&model, &report, "diagram-workflow-backend");
    let Some(SolveAssignment::CandidateSelection(assignment)) = report.assignment.as_ref() else {
        panic!("expected candidate-selection assignment");
    };
    assert_eq!(assignment.get("label:a"), Some(&EntityId::from("north")));
    assert_eq!(assignment.get("route:a"), Some(&EntityId::from("detour")));
    assert!(report.evidence.contains(&SolveEvidence::Lowering {
        evidence: LoweringEvidence::Lowered {
            target: LoweringTarget::CandidateSelection,
        },
    }));
}

#[test]
fn candidate_workflow_returns_public_output_assignment() {
    let mut builder = ModelBuilder::new("public-candidate-output");
    builder
        .add_choice_item("label_internal", ["north", "south"])
        .add_exact_one("label_internal")
        .add_candidate_cost(
            candidate("label_internal", "south"),
            "label:prefer-south",
            1,
            -1,
            "prefer south",
        )
        .add_output("label", "label_internal")
        .add_output("label:is-north", candidate("label_internal", "north"))
        .add_output("label:is-south", candidate("label_internal", "south"));
    let Ok(model) = builder.finish() else {
        panic!("expected candidate model with output alias to validate");
    };

    let report = SolveRequest::candidate_selection(&model, &SmallCandidateSelectionBackend)
        .with_budget(CpSolveBudget::assignment_limit(4))
        .solve();

    assert_candidate_backend_assignment_checked(&model, &report, "public-candidate-backend");
    let Some(SolveAssignment::CandidateSelection(assignment)) = report.assignment.as_ref() else {
        panic!("expected candidate-selection assignment");
    };
    assert_eq!(assignment.get("label"), Some(&EntityId::from("south")));
    assert_eq!(
        assignment.get("label:is-south"),
        Some(&EntityId::from("south"))
    );
    assert_eq!(assignment.get("label:is-north"), None);
    assert_eq!(assignment.get("label_internal"), None);
    let Some(SolveBackendReport::CandidateSelection(backend_report)) =
        report.backend_report.as_ref()
    else {
        panic!("expected candidate backend report");
    };
    let Some(backend_assignment) = backend_report.assignment() else {
        panic!("expected raw backend assignment");
    };
    assert_eq!(
        backend_assignment.get("label_internal"),
        Some(&EntityId::from("south"))
    );
}

fn assert_exact_backend_assignment_checked(model: &ModelIr, report: &SolveReport, id: &str) {
    let Ok(lowering) = model.lower_to_cp_model() else {
        panic!("test model should lower to finite-domain CP");
    };
    let Some(SolveBackendReport::ExactCp(backend_report)) = report.backend_report.as_ref() else {
        panic!("expected exact backend report");
    };
    let Some(assignment) = backend_report.assignment() else {
        panic!("expected exact backend assignment");
    };
    let check = check_cp_assignment(&lowering.model, assignment, id);
    assert!(check.valid, "checker failures: {:?}", check.failures);
}

fn assert_candidate_backend_assignment_checked(model: &ModelIr, report: &SolveReport, id: &str) {
    let Ok(lowering) = model.lower_to_candidate_selection_problem() else {
        panic!("test model should lower to candidate selection");
    };
    let Some(SolveBackendReport::CandidateSelection(backend_report)) =
        report.backend_report.as_ref()
    else {
        panic!("expected candidate-selection backend report");
    };
    let Some(assignment) = backend_report.assignment() else {
        panic!("expected candidate-selection backend assignment");
    };
    let check = check_candidate_selection_assignment(&lowering.problem, assignment, id);
    assert!(check.valid, "checker failures: {:?}", check.failures);
}

#[test]
fn full_preflight_failure_keeps_nested_evidence() {
    let mut builder = ModelBuilder::new("unsupported-budget-workflow");
    builder
        .add_enumerated_integer("x", vec![0, 1])
        .add_equals_constant("x", 1);
    let Ok(model) = builder.finish() else {
        panic!("expected exact model to validate");
    };

    let report = SolveRequest::exact_cp(&model, &SmallFiniteDomainBackend)
        .with_budget(CpSolveBudget::time_limit(std::time::Duration::from_millis(
            1,
        )))
        .with_evidence_level(SolveEvidenceLevel::Full)
        .solve();

    assert!(matches!(report.status, CpSolveStatus::Unsupported { .. }));
    assert!(report.backend_report.is_none());
    assert!(report.evidence.contains(&SolveEvidence::Target {
        target: BackendTarget::FiniteDomainCp,
    }));
    assert!(report.evidence.contains(&SolveEvidence::Lowering {
        evidence: LoweringEvidence::Lowered {
            target: LoweringTarget::FiniteDomainCp,
        },
    }));
    assert!(report.evidence.contains(&SolveEvidence::Support {
        evidence: BackendEvidence::capability_claim(
            constraint_solver_core::BackendSlot::new(3),
            BackendTarget::FiniteDomainCp,
        ),
    }));
}

#[test]
fn unsupported_lowering_stops_before_backend_runtime() {
    let mut builder = ModelBuilder::new("mixed-workflow");
    builder
        .add_bounded_integer("x", 0, 1)
        .add_choice_item("label", ["left", "right"])
        .add_exact_one("label")
        .add_minimize_abs("x", 0, 1, "distance:x", "x distance")
        .add_candidate_cost(candidate("label", "left"), "label:left", 1, 1, "left cost");
    let Ok(model) = builder.finish() else {
        panic!("expected mixed model to validate before target lowering");
    };

    let report = SolveRequest::exact_cp(&model, &SmallFiniteDomainBackend).solve();

    assert!(matches!(report.status, CpSolveStatus::Unsupported { .. }));
    assert!(report.backend_report.is_none());
    assert!(report.assignment.is_none());
    assert!(!report.support_report.supported);
    assert!(
        report
            .support_report
            .diagnostics
            .iter()
            .any(|issue| { issue.kind == CapabilityIssueKind::UnsupportedFeature })
    );
    let SolveLoweringReport::Unsupported { diagnostics, .. } = report.lowering_report else {
        panic!("expected unsupported lowering report");
    };
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| { diagnostic.kind == LoweringDiagnosticKind::UnsupportedMixedModel })
    );
}
