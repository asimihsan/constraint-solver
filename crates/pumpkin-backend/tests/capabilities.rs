// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Pumpkin capability and preflight conformance tests.

use std::{num::NonZeroU64, time::Duration};

use constraint_solver_core::{
    AdapterLimitation, BackendEncodingKind, BackendEvidence, BackendTarget, BudgetKind,
    CandidateCost, CandidateCostSource, CandidateRef, CandidateSelectionBackend as _,
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionProblem,
    CandidateSelectionStatus, CandidateTupleCost, CapabilityFeature, CapabilityIssueKind,
    ConstraintBackend as _, CpConstraint, CpModel, CpObjectiveTerm, CpSolveBudget, CpSolveStatus,
    CpVariable, EntityId, FeatureKey,
};
use constraint_solver_pumpkin_backend::{PumpkinBackend, PumpkinCandidateSelectionBackend};

#[path = "support/candidate_request.rs"]
mod candidate_request;
use candidate_request::report as solve_candidate;

fn assert_pumpkin_deterministic_budget(budgets: &[BudgetKind]) {
    assert!(
        budgets.contains(&BudgetKind::SearchCycleLimit),
        "Pumpkin should advertise deterministic search-cycle work budgets"
    );
    assert!(
        !budgets.contains(&BudgetKind::SplitSearchCycleLimit),
        "Pumpkin's termination hook is one counter over its whole solver loop \
         and cannot tell a branching poll from a propagation poll, so it must \
         not advertise a split limit it refuses at solve time"
    );
}

/// Every budget shape, on the **exact** facade: what preflight says and what
/// the solve does must agree in both directions.
///
/// The candidate facade has the same law in
/// `constraint-solver-conflict-graph-backend`'s
/// `search_cycle_budget_laws::every_backend_accepts_exactly_the_budgets_it_advertises`;
/// this is the half that lives on `ConstraintBackend`, which that law cannot
/// reach because it is a different trait. Capabilities and runtime admission
/// are two independently maintained lists, so their agreement is a property
/// that has to be checked rather than one the types provide.
#[test]
fn pumpkin_exact_accepts_exactly_the_budgets_it_advertises() {
    let backend = PumpkinBackend;
    let capabilities = backend.capabilities();
    let model = exact_model();
    let one = NonZeroU64::MIN;
    for budget in [
        CpSolveBudget::unbounded(),
        CpSolveBudget::AssignmentLimit(one),
        CpSolveBudget::search_cycle_limit(one),
        CpSolveBudget::split_search_cycle_limit(one, one),
        CpSolveBudget::time_limit(Duration::from_millis(1)),
    ] {
        let advertised = capabilities.supports_budget(budget);
        let preflight = backend.support_report(&model, budget).supported;
        assert_eq!(
            advertised,
            preflight,
            "capability and preflight disagree for {}",
            budget.label()
        );
        let accepted = !matches!(
            backend.solve(&model, budget).status(),
            CpSolveStatus::Unsupported { .. }
        );
        assert_eq!(
            advertised,
            accepted,
            "capability and the solve disagree for {}",
            budget.label()
        );
    }
}

fn assert_exact_search_cycle_supported(backend: &PumpkinBackend, model: &CpModel) {
    let budget =
        CpSolveBudget::search_cycle_limit(NonZeroU64::new(10_000).unwrap_or(NonZeroU64::MIN));
    assert!(
        backend.support_report(model, budget).supported,
        "Pumpkin exact should preflight deterministic search-cycle limits"
    );
    assert!(
        !matches!(
            backend.solve(model, budget).status(),
            CpSolveStatus::Unsupported { .. }
        ),
        "Pumpkin exact should execute deterministic search-cycle limits"
    );
}

fn assert_candidate_search_cycle_supported(
    backend: &PumpkinCandidateSelectionBackend,
    problem: &CandidateSelectionProblem,
) {
    let report = solve_candidate(
        backend,
        problem,
        CpSolveBudget::search_cycle_limit(NonZeroU64::MIN),
    );
    assert!(
        !matches!(
            report.status(),
            CandidateSelectionStatus::Unsupported { .. }
        ),
        "search-cycle request should be supported: {report:?}"
    );
}

#[test]
fn pumpkin_exact_capabilities_report_budget_and_adapter_limits() {
    let backend = PumpkinBackend;
    let capabilities = backend.capabilities();
    assert_eq!(capabilities.target, BackendTarget::FiniteDomainCp);
    assert!(capabilities.supports_feature(CapabilityFeature::AllDifferent));
    assert!(capabilities.supports_feature(CapabilityFeature::MinimizeAbsObjective));
    assert!(capabilities.supports_feature(CapabilityFeature::DenseFiniteDomainValueCodes));
    assert!(!capabilities.supports_feature(CapabilityFeature::AssignmentCountEvidence));
    assert!(capabilities.budgets.contains(&BudgetKind::TimeLimit));
    assert_pumpkin_deterministic_budget(&capabilities.budgets);
    assert!(!capabilities.budgets.contains(&BudgetKind::AssignmentLimit));

    let model = exact_model();
    let supported =
        backend.support_report(&model, CpSolveBudget::time_limit(Duration::from_secs(1)));
    assert!(supported.supported);
    assert_exact_search_cycle_supported(&backend, &model);
    let assignment_budget = backend.support_report(&model, CpSolveBudget::assignment_limit(1));
    assert!(!assignment_budget.supported);
    assert!(
        assignment_budget
            .diagnostics
            .iter()
            .any(|issue| issue.kind == CapabilityIssueKind::UnsupportedBudget)
    );

    let out_of_range = CpModel::new("out-of-range")
        .with_variable(CpVariable::new("x", vec![i64::from(i32::MAX) + 1]));
    let dense_supported = backend.support_report(&out_of_range, CpSolveBudget::unbounded());
    assert!(dense_supported.supported);
    assert!(dense_supported.evidence.iter().any(|entry| *entry
        == BackendEvidence::EncodingKind {
            backend: constraint_solver_core::BackendSlot::new(1),
            kind: BackendEncodingKind::DenseValueCodes,
        }));

    let dense_objective = CpModel::new("dense-objective")
        .with_variable(CpVariable::new("x", vec![i64::from(i32::MAX) + 1]))
        .with_objective_term(CpObjectiveTerm::MinimizeAbs {
            variable: EntityId::from("x"),
            target: i64::from(i32::MAX) + 1,
            weight: 1,
            feature: FeatureKey::from("dense-objective"),
        });
    let unsupported_dense_objective =
        backend.support_report(&dense_objective, CpSolveBudget::unbounded());
    assert!(!unsupported_dense_objective.supported);
    assert!(unsupported_dense_objective.diagnostics.iter().any(|issue| {
        issue.adapter_limitation == Some(AdapterLimitation::PumpkinDenseValueCodeObjectiveEncoding)
    }));

    let ignored_zero_weight_target = CpModel::new("ignored-zero-weight-target")
        .with_variable(CpVariable::new("x", vec![0]))
        .with_objective_term(CpObjectiveTerm::MinimizeAbs {
            variable: EntityId::from("x"),
            target: i64::from(i32::MAX) + 1,
            weight: 0,
            feature: FeatureKey::from("ignored-target"),
        });
    assert!(
        backend
            .support_report(&ignored_zero_weight_target, CpSolveBudget::unbounded())
            .supported
    );
    assert_eq!(
        backend
            .solve(&ignored_zero_weight_target, CpSolveBudget::unbounded())
            .status(),
        CpSolveStatus::Optimal
    );

    let valid_infeasible = CpModel::new("valid-infeasible")
        .with_variable(CpVariable::new("x", vec![0]))
        .with_constraint(CpConstraint::EqualsConstant {
            variable: EntityId::from("x"),
            value: 1,
        });
    assert!(
        backend
            .support_report(&valid_infeasible, CpSolveBudget::unbounded())
            .supported
    );
    let report = backend.solve(&valid_infeasible, CpSolveBudget::unbounded());
    assert_eq!(report.status(), CpSolveStatus::Infeasible);
    assert_eq!(report.assignments_visited(), None);
}

#[test]
fn pumpkin_exact_support_report_rejects_missing_declared_features() {
    let backend = PumpkinBackend;
    let narrowed = backend.capabilities().with_features([
        CapabilityFeature::FiniteDomainVariables,
        CapabilityFeature::WeightedObjective,
        CapabilityFeature::MinimizeAbsObjective,
    ]);

    let support = backend.support_report_with_capabilities(
        &exact_model(),
        CpSolveBudget::unbounded(),
        &narrowed,
    );

    assert!(!support.supported);
    assert!(support.diagnostics.iter().any(|issue| {
        issue.kind == CapabilityIssueKind::UnsupportedFeature
            && issue.feature == Some(CapabilityFeature::NotEqual)
    }));
}

#[test]
fn pumpkin_candidate_capabilities_report_dense_ordinals_and_objective_limits() {
    let backend = PumpkinCandidateSelectionBackend;
    let capabilities = backend.capabilities();
    assert_eq!(capabilities.target, BackendTarget::CandidateSelection);
    assert!(capabilities.supports_feature(CapabilityFeature::ExactOneChoices));
    assert!(capabilities.supports_feature(CapabilityFeature::DenseBackendOrdinals));
    assert!(capabilities.supports_feature(CapabilityFeature::CandidateTupleCosts));
    assert!(
        capabilities
            .adapter_limitations
            .contains(&AdapterLimitation::PumpkinCandidateTupleCostEncoding)
    );
    assert!(!capabilities.supports_feature(CapabilityFeature::AssignmentCountEvidence));
    assert!(capabilities.budgets.contains(&BudgetKind::TimeLimit));
    assert_pumpkin_deterministic_budget(&capabilities.budgets);
    assert!(!capabilities.budgets.contains(&BudgetKind::AssignmentLimit));

    let problem = candidate_problem();
    assert!(!matches!(
        solve_candidate(
            &backend,
            &problem,
            CpSolveBudget::time_limit(Duration::from_secs(1)),
        )
        .status(),
        CandidateSelectionStatus::Unsupported { .. }
    ));
    assert_candidate_search_cycle_supported(&backend, &problem);
    let assignment_budget = solve_candidate(&backend, &problem, CpSolveBudget::assignment_limit(1));
    assert!(matches!(
        assignment_budget.status(),
        CandidateSelectionStatus::Unsupported { .. }
    ));

    let overflow = CandidateSelectionProblem::new("overflow")
        .with_item(item("a", ["baseline", "x"]))
        .with_cost(CandidateCost::new(
            CandidateRef::new("a", "x"),
            "overflow",
            1,
            i64::from(i32::MAX) + 1,
            "pumpkin i32 cost range overflow",
        ));
    // Magnitude is no longer a capability boundary: an over-range cost is
    // fitted and the approximation declared, so support holds.
    let overflow_report = solve_candidate(&backend, &overflow, CpSolveBudget::unbounded());
    assert!(!matches!(
        overflow_report.status(),
        CandidateSelectionStatus::Unsupported { .. }
    ));

    let report = solve_candidate(&backend, &problem, CpSolveBudget::unbounded());
    assert_eq!(report.assignments_visited(), None);
    assert_eq!(
        report.backend(),
        constraint_solver_core::BackendSlot::new(1)
    );

    let tuple_cost = candidate_tuple_problem();
    let tuple_report = solve_candidate(&backend, &tuple_cost, CpSolveBudget::unbounded());
    assert!(!matches!(
        tuple_report.status(),
        CandidateSelectionStatus::Unsupported { .. }
    ));
}

#[test]
fn pumpkin_candidate_request_rejects_oversized_tuple_cost_tables() {
    let backend = PumpkinCandidateSelectionBackend;
    let problem = oversized_tuple_cost_problem();

    let report = solve_candidate(&backend, &problem, CpSolveBudget::unbounded());
    let CandidateSelectionStatus::Unsupported { .. } = report.status() else {
        panic!("oversized tuple table should be unsupported");
    };
    assert!(report.evidence().iter().any(|evidence| matches!(
        evidence,
        BackendEvidence::CandidateSelectionTerminalCause {
            cause:
                constraint_solver_core::CandidateSelectionTerminalCause::ObjectiveEncoding {
                    cause:
                        constraint_solver_core::CandidateSelectionObjectiveEncodingCause::TupleCostTableTooLarge {
                            feature,
                            row_count: 1_771_561,
                            limit: 100_000,
                        },
                    },
            ..
        } if feature == &FeatureKey::from("oversized-tuple-cost")
    )));
}

#[test]
fn pumpkin_candidate_quantizes_a_tuple_cost_above_the_i32_bound() {
    let problem = CandidateSelectionProblem::new("tuple-i32-overflow")
        .with_item(item("a", ["left", "right"]))
        .with_item(item("b", ["left", "right"]))
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([
                    CandidateRef::new("a", "right"),
                    CandidateRef::new("b", "right"),
                ])
                .feature("tuple-i32-overflow")
                .weight(1)
                .value(i64::from(i32::MAX) + 1)
                .description("tuple cost above Pumpkin i32 objective bound")
                .sources([CandidateCostSource::new("fixture:pumpkin-capability-limit")])
                .build(),
        );

    assert_candidate_objective_quantized(&problem);
}

#[test]
fn pumpkin_candidate_quantizes_a_mixed_unary_and_tuple_objective_bound() {
    let problem = CandidateSelectionProblem::new("mixed-objective-bound")
        .with_item(item("a", ["baseline", "expensive"]))
        .with_item(item("b", ["left", "right"]))
        .with_item(item("c", ["left", "right"]))
        .with_cost(CandidateCost::new(
            CandidateRef::new("a", "expensive"),
            "unary-upper",
            1,
            i64::from(i32::MAX),
            "largest native Pumpkin unary upper bound",
        ))
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([
                    CandidateRef::new("b", "right"),
                    CandidateRef::new("c", "right"),
                ])
                .feature("tuple-plus-one")
                .weight(1)
                .value(1)
                .description("tuple cost pushes aggregate objective upper above i32")
                .sources([CandidateCostSource::new("fixture:pumpkin-capability-limit")])
                .build(),
        );

    assert_candidate_objective_quantized(&problem);
}

#[test]
fn pumpkin_candidate_capability_vocabulary_states_missing_declared_features() {
    let backend = PumpkinCandidateSelectionBackend;
    let narrowed = backend.capabilities().with_features([
        CapabilityFeature::ExactOneChoices,
        CapabilityFeature::WeightedObjective,
    ]);

    assert!(!narrowed.supports_feature(CapabilityFeature::CandidateCosts));
    assert!(!narrowed.supports_feature(CapabilityFeature::CandidateConflicts));
}

/// An over-range objective magnitude must SOLVE with a declared approximation.
///
/// These cases previously asserted a refusal. The refusal was the defect: it
/// made every affected repair attempt look like an unsupported operator and
/// cost the search the whole visit. Quantization is total on magnitude, so the
/// only remaining obligation is to declare the error.
fn assert_candidate_objective_quantized(problem: &CandidateSelectionProblem) {
    let backend = PumpkinCandidateSelectionBackend;
    let report = solve_candidate(&backend, problem, CpSolveBudget::unbounded());
    assert!(
        !matches!(
            report.status(),
            CandidateSelectionStatus::Unsupported { .. }
        ),
        "{:?}",
        report.status()
    );
    assert!(
        report.evidence().iter().any(|evidence| matches!(
            evidence,
            BackendEvidence::ObjectiveWeightQuantization { .. }
        )),
        "an approximate objective must declare its quantization: {:?}",
        report.evidence()
    );
}

fn exact_model() -> CpModel {
    CpModel::new("exact")
        .with_variable(CpVariable::new("x", vec![0, 1, 2]))
        .with_variable(CpVariable::new("y", vec![0, 1, 2]))
        .with_constraint(CpConstraint::NotEqual {
            left: EntityId::from("x"),
            right: EntityId::from("y"),
        })
        .with_objective_term(CpObjectiveTerm::MinimizeAbs {
            variable: EntityId::from("x"),
            target: 1,
            weight: 1,
            feature: FeatureKey::from("x-target"),
        })
}

fn candidate_problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("candidate")
        .with_item(item("a", ["left", "right"]))
        .with_item(item("b", ["left", "right"]))
        .with_cost(CandidateCost::new(
            CandidateRef::new("a", "left"),
            "a-left",
            1,
            1,
            "left cost",
        ))
}

fn candidate_tuple_problem() -> CandidateSelectionProblem {
    candidate_problem().with_tuple_cost(
        CandidateTupleCost::builder()
            .candidates([
                CandidateRef::new("a", "right"),
                CandidateRef::new("b", "right"),
            ])
            .feature("tuple-cost")
            .weight(1)
            .value(-1)
            .description("tuple cost")
            .sources([CandidateCostSource::new("fixture:pumpkin-capabilities")])
            .build(),
    )
}

fn oversized_tuple_cost_problem() -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new("oversized-tuple-cost");
    let mut tuple_candidates = Vec::new();
    for item_index in 0_usize..6_usize {
        let item_id = EntityId::from(format!("item:{item_index}"));
        let candidates = (0_usize..11_usize)
            .map(|candidate_index| {
                CandidateSelectionCandidate::new(format!("candidate:{candidate_index}"))
            })
            .collect();
        tuple_candidates.push(CandidateRef::new(item_id.clone(), "candidate:0"));
        problem = problem.with_item(CandidateSelectionItem::new(item_id, candidates));
    }
    problem.with_tuple_cost(
        CandidateTupleCost::builder()
            .candidates(tuple_candidates)
            .feature("oversized-tuple-cost")
            .weight(1)
            .value(1)
            .description("tuple cost whose exact table is intentionally too large")
            .sources([CandidateCostSource::new("fixture:pumpkin-capability-limit")])
            .build(),
    )
}

fn item(id: &str, candidates: impl IntoIterator<Item = &'static str>) -> CandidateSelectionItem {
    CandidateSelectionItem::new(
        id,
        candidates
            .into_iter()
            .map(CandidateSelectionCandidate::new)
            .collect(),
    )
}

/// The law: **neither Pumpkin backend declares `Assumptions` or `UnsatCores`
/// yet**, stated here because these are the capabilities an explanation path
/// would have to turn on, and Pumpkin is the backend whose solver can actually
/// supply them.
///
/// The corresponding core test checks the backends defined in that crate.
/// This test checks both Pumpkin adapters.
#[test]
fn no_pumpkin_backend_declares_assumptions_or_unsat_cores_yet() {
    let dispositions = [
        ("pumpkin", PumpkinBackend.capabilities()),
        (
            "pumpkin-candidate-selection",
            PumpkinCandidateSelectionBackend.capabilities(),
        ),
    ];
    for (name, capabilities) in dispositions {
        for feature in [
            CapabilityFeature::Assumptions,
            CapabilityFeature::UnsatCores,
        ] {
            assert!(
                !capabilities.supports_feature(feature),
                "{name} declares {feature:?}; if Pumpkin now exposes it, the \
                 explanation path must land with it and this law must be updated"
            );
        }
    }
}
