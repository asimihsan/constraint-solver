// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    missing_docs,
    reason = "integration fixture backend is private test API"
)]

use constraint_solver_core::{
    AdapterLimitation, BackendCapabilities, BackendEvidence, BackendSlot, BackendTarget,
    BudgetKind, CandidateSelectionBackend, CandidateSelectionCommonEvidence,
    CandidateSelectionProblem, CandidateSelectionRepairBackend, CandidateSelectionReport,
    CandidateSelectionSolveRequest, CandidateSelectionTerminalCause, CapabilityFeature,
    CapabilityIssueKind, ConstraintBackend as _, CpConstraint, CpModel, CpSolveBudget,
    CpSolveStatus, CpVariable, EntityId, HeuristicRepairBackend, RepairBackend as _, RepairMode,
    RepairResult, SmallCandidateSelectionBackend, SmallFiniteDomainBackend, StatusFamily,
    ValidatedCandidateModel,
};
use std::num::{NonZeroU64, NonZeroUsize};

#[path = "support/backend_capabilities_fixtures.rs"]
mod fixtures;
use fixtures::{feasible_problem, infeasible_problem, item, repair_subproblem};
#[test]
fn small_exact_capabilities_match_preflight_and_runtime_boundaries() {
    let backend = SmallFiniteDomainBackend;
    let capabilities = backend.capabilities();
    assert_eq!(capabilities.target, BackendTarget::FiniteDomainCp);
    assert!(capabilities.supports_feature(CapabilityFeature::AllDifferent));
    assert!(capabilities.supports_feature(CapabilityFeature::AssignmentCountEvidence));
    assert!(capabilities.budgets.contains(&BudgetKind::AssignmentLimit));
    assert!(!capabilities.budgets.contains(&BudgetKind::TimeLimit));

    let valid_infeasible = CpModel::new("valid-infeasible")
        .with_variable(CpVariable::new("x", vec![0]))
        .with_constraint(CpConstraint::EqualsConstant {
            variable: EntityId::from("x"),
            value: 1,
        });
    let support = backend.support_report(&valid_infeasible, CpSolveBudget::assignment_limit(4));
    assert!(support.supported);
    assert_eq!(
        support.diagnostics,
        Vec::<constraint_solver_core::CapabilityIssue>::new()
    );
    assert_eq!(
        backend
            .solve(&valid_infeasible, CpSolveBudget::assignment_limit(4))
            .status(),
        CpSolveStatus::Infeasible
    );

    let duplicate = CpModel::new("duplicate")
        .with_variable(CpVariable::new("x", vec![0]))
        .with_variable(CpVariable::new("x", vec![1]));
    let invalid = backend.support_report(&duplicate, CpSolveBudget::unbounded());
    assert!(!invalid.supported);
    assert!(
        invalid
            .diagnostics
            .iter()
            .any(|issue| issue.kind == CapabilityIssueKind::InvalidModel)
    );

    let unsupported_budget = backend.support_report(
        &valid_infeasible,
        CpSolveBudget::time_limit(std::time::Duration::from_millis(1)),
    );
    assert!(!unsupported_budget.supported);
    assert!(
        unsupported_budget
            .diagnostics
            .iter()
            .any(|issue| issue.kind == CapabilityIssueKind::UnsupportedBudget)
    );

    let encoded = serde_json::to_string(&capabilities).expect("capabilities serialize");
    assert!(encoded.contains("small-finite-domain"));
}
#[test]
fn small_candidate_capabilities_preserve_public_ids_and_budget_truth() {
    let backend = SmallCandidateSelectionBackend;
    let capabilities = backend.capabilities();
    assert_eq!(capabilities.target, BackendTarget::CandidateSelection);
    assert!(capabilities.supports_feature(CapabilityFeature::ExactOneChoices));
    assert!(capabilities.supports_feature(CapabilityFeature::CandidateConflicts));
    assert!(capabilities.supports_feature(CapabilityFeature::CandidateCosts));
    assert!(capabilities.supports_feature(CapabilityFeature::CandidateTupleCosts));
    assert!(!capabilities.supports_feature(CapabilityFeature::DenseBackendOrdinals));
    assert!(capabilities.budgets.contains(&BudgetKind::AssignmentLimit));
    assert!(!capabilities.budgets.contains(&BudgetKind::TimeLimit));

    let problem = feasible_problem();
    let report = solve_candidate(&backend, problem, CpSolveBudget::assignment_limit(8));
    assert_eq!(report.assignments_visited(), Some(4));
    assert_eq!(
        report
            .assignment()
            .and_then(|assignment| assignment.get("left").cloned()),
        Some(EntityId::from("ok"))
    );

    let duplicate = CandidateSelectionProblem::new("duplicate")
        .with_item(item("x", ["a"]))
        .with_item(item("x", ["b"]));
    let Err(_error) = ValidatedCandidateModel::new(&duplicate) else {
        std::process::abort();
    };
}
#[test]
fn small_backends_reject_search_cycle_limits_in_preflight_and_runtime() {
    let budget = CpSolveBudget::search_cycle_limit(NonZeroU64::MIN);
    let model =
        CpModel::new("small-exact-cycle-limit").with_variable(CpVariable::new("x", vec![0, 1]));
    let exact = SmallFiniteDomainBackend;
    assert!(!exact.support_report(&model, budget).supported);
    assert_eq!(
        exact.solve(&model, budget).status(),
        CpSolveStatus::Unsupported {
            reason: "backend small-finite-domain does not support search-cycle budget search-cycle-limit:1"
                .to_owned(),
        }
    );

    let problem = feasible_problem();
    let candidate = SmallCandidateSelectionBackend;
    let report = solve_candidate(&candidate, problem, budget);
    assert!(matches!(report.status(), CpSolveStatus::Unsupported { .. }));
    assert!(
        report.evidence().iter().any(|evidence| matches!(
            evidence,
            BackendEvidence::CandidateSelectionTerminalCause {
                cause: CandidateSelectionTerminalCause::UnsupportedBudget {
                    budget: observed,
                },
                ..
            } if *observed == budget
        )),
        "candidate unsupported evidence must retain the exact rejected budget"
    );
}
#[test]
fn support_preflight_rejects_features_not_declared_by_exact_capabilities() {
    let backend = SmallFiniteDomainBackend;
    let capabilities = BackendCapabilities::new("partial-exact", BackendTarget::FiniteDomainCp)
        .with_features([CapabilityFeature::FiniteDomainVariables])
        .with_budgets([BudgetKind::Unbounded]);
    let model = CpModel::new("needs-hard-constraint-support")
        .with_variable(CpVariable::new("left", vec![0, 1]))
        .with_variable(CpVariable::new("right", vec![0, 1]))
        .with_constraint(CpConstraint::NotEqual {
            left: EntityId::from("left"),
            right: EntityId::from("right"),
        });

    let support =
        backend.support_report_with_capabilities(&model, CpSolveBudget::unbounded(), &capabilities);

    assert!(!support.supported);
    assert!(support.diagnostics.iter().any(|issue| {
        issue.kind == CapabilityIssueKind::UnsupportedFeature
            && issue.feature == Some(CapabilityFeature::HardConstraints)
    }));
    assert!(support.diagnostics.iter().any(|issue| {
        issue.kind == CapabilityIssueKind::UnsupportedFeature
            && issue.feature == Some(CapabilityFeature::NotEqual)
    }));
}
#[test]
fn candidate_capability_vocabulary_states_each_missing_feature() {
    let capabilities =
        BackendCapabilities::new("partial-candidate", BackendTarget::CandidateSelection)
            .with_features([CapabilityFeature::ExactOneChoices])
            .with_budgets([BudgetKind::Unbounded]);

    for feature in [
        CapabilityFeature::CandidateConflicts,
        CapabilityFeature::CandidateCosts,
        CapabilityFeature::CandidateTupleCosts,
    ] {
        assert!(!capabilities.supports_feature(feature));
    }
}

#[test]
fn repair_capabilities_cover_support_runtime_and_deferred_features() {
    let backend = CandidateSelectionRepairBackend::new(SmallCandidateSelectionBackend);
    let capabilities = backend.backend_capabilities();
    assert_eq!(capabilities.target, BackendTarget::Repair);
    assert!(capabilities.supports_feature(CapabilityFeature::ExactOneChoices));
    assert!(capabilities.supports_feature(CapabilityFeature::RepairLocalOptimalityProof));
    assert!(capabilities.budgets.contains(&BudgetKind::AssignmentLimit));

    let missing_model = repair_subproblem(None, 16, RepairMode::Feasibility);
    let missing_support = backend.support_report(&missing_model);
    assert!(!missing_support.supported);
    assert!(
        missing_support
            .diagnostics
            .iter()
            .any(|issue| issue.adapter_limitation
                == Some(AdapterLimitation::CandidateSelectionRepairModelRequired))
    );

    let infeasible = repair_subproblem(Some(infeasible_problem()), 16, RepairMode::Feasibility);
    assert!(backend.support_report(&infeasible).supported);
    assert_eq!(
        backend.repair(&infeasible),
        RepairResult::Infeasible { core: Vec::new() }
    );

    let timeout = repair_subproblem(Some(feasible_problem()), 1, RepairMode::Feasibility);
    assert!(backend.support_report(&timeout).supported);
    assert_eq!(backend.repair(&timeout), RepairResult::Timeout);

    let heuristic = HeuristicRepairBackend;
    let unsupported_mode = repair_subproblem(None, 16, RepairMode::LocalOptimalityProof);
    let mode_support = heuristic.support_report(&unsupported_mode);
    assert!(!mode_support.supported);
    assert!(
        mode_support
            .diagnostics
            .iter()
            .any(|issue| issue.kind == CapabilityIssueKind::UnsupportedFeature)
    );
    assert!(matches!(
        heuristic.repair(&unsupported_mode),
        RepairResult::Unsupported { .. }
    ));

    let unsupported_model =
        repair_subproblem(Some(feasible_problem()), 16, RepairMode::Feasibility);
    let model_support = heuristic.support_report(&unsupported_model);
    assert!(!model_support.supported);
    assert!(model_support.diagnostics.iter().any(|issue| issue.kind
        == CapabilityIssueKind::UnsupportedFeature
        && issue.feature == Some(CapabilityFeature::ExactOneChoices)));
    assert!(matches!(
        heuristic.repair(&unsupported_model),
        RepairResult::Unsupported { .. }
    ));
}

#[test]
fn candidate_repair_capabilities_do_not_overclaim_wrapped_backend_features() {
    let backend = CandidateSelectionRepairBackend::new(ChoiceOnlyCandidateBackend);
    let capabilities = backend.backend_capabilities();
    assert!(capabilities.supports_feature(CapabilityFeature::ExactOneChoices));
    assert!(!capabilities.supports_feature(CapabilityFeature::HardConstraints));
    assert!(!capabilities.supports_feature(CapabilityFeature::CandidateConflicts));
    assert!(!capabilities.supports_feature(CapabilityFeature::WeightedObjective));
    assert!(!capabilities.supports_feature(CapabilityFeature::CandidateCosts));
    assert!(!capabilities.supports_feature(CapabilityFeature::CandidateTupleCosts));
    assert!(!capabilities.supports_feature(CapabilityFeature::RepairLocalOptimalityProof));
    assert!(
        !capabilities
            .status_families
            .contains(&StatusFamily::Optimal)
    );

    let support = backend.support_report(&repair_subproblem(
        Some(feasible_problem()),
        16,
        RepairMode::Feasibility,
    ));

    assert!(!support.supported);
    assert!(support.diagnostics.iter().any(|issue| {
        issue.kind == CapabilityIssueKind::UnsupportedFeature
            && issue.feature == Some(CapabilityFeature::CandidateConflicts)
    }));
    assert!(support.diagnostics.iter().any(|issue| {
        issue.kind == CapabilityIssueKind::UnsupportedFeature
            && issue.feature == Some(CapabilityFeature::CandidateCosts)
    }));
    assert!(support.diagnostics.iter().any(|issue| {
        issue.kind == CapabilityIssueKind::UnsupportedFeature
            && issue.feature == Some(CapabilityFeature::CandidateTupleCosts)
    }));
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct ChoiceOnlyCandidateBackend;

/// Candidate backend fixture with explicit diagnostics evidence.
#[cfg(feature = "diagnostics")]
const CHOICE_ONLY_NAMESPACE: constraint_solver_core::EvidenceNamespace =
    constraint_solver_core::EvidenceNamespace::new("constraint-solver.test.choice-only");

#[cfg(feature = "diagnostics")]
impl constraint_solver_core::EvidenceContributor for ChoiceOnlyCandidateBackend {
    fn evidence_namespace(&self) -> constraint_solver_core::EvidenceNamespace {
        CHOICE_ONLY_NAMESPACE
    }

    fn contribute(
        &self,
    ) -> Result<constraint_solver_core::EvidenceFragment, constraint_solver_core::EvidenceError>
    {
        constraint_solver_core::EvidenceFragment::new(
            CHOICE_ONLY_NAMESPACE,
            1,
            &self.capabilities(),
        )
    }
}

impl CandidateSelectionBackend for ChoiceOnlyCandidateBackend {
    fn backend_slot(&self) -> BackendSlot {
        BackendSlot::new(100)
    }

    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities::new("choice-only-candidate", BackendTarget::CandidateSelection)
            .with_features([
                CapabilityFeature::ExactOneChoices,
                CapabilityFeature::DeterministicLimits,
            ])
            .with_budgets([BudgetKind::Unbounded, BudgetKind::AssignmentLimit])
    }

    fn solve_request(
        &self,
        request: CandidateSelectionSolveRequest,
    ) -> constraint_solver_core::CandidateSelectionOutcome {
        let backend = BackendSlot::new(100);
        let cause = CandidateSelectionTerminalCause::WorkNotStarted;
        let common = CandidateSelectionCommonEvidence::not_started()
            .backend(backend)
            .problem_shape(request.model().index().problem_shape())
            .pool_request(request.pool())
            .budget(request.budget())
            .call();
        constraint_solver_core::CandidateSelectionOutcome::unsupported_from_common()
            .problem(request.model().problem().name.as_str())
            .common(common)
            .cause(cause)
            .call()
    }
}

fn solve_candidate(
    backend: &impl CandidateSelectionBackend,
    problem: CandidateSelectionProblem,
    budget: CpSolveBudget,
) -> CandidateSelectionReport {
    let request = CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(&problem).unwrap_or_else(|_| std::process::abort()))
        .budget(budget)
        .pool(constraint_solver_core::CandidateSelectionPoolRequest::new(
            NonZeroUsize::MIN,
            constraint_solver_core::CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build();
    backend.solve_request(request).into_report()
}

/// The law: **no backend this crate ships declares `Assumptions` or
/// `UnsatCores` today, and each disposition is stated explicitly.**
///
/// This existed only as an unreachable test inside a consumer's vendored mirror
/// — a workspace no gate could build, asserting a frozen mirror revision that
/// had already moved, so it was red and unrun for its whole life. The claim it
/// was making is real and belongs here; the mirror provenance it was welded to
/// does not, and dies with the mirror.
///
/// Why it is worth a law rather than a comment: the explanation surface is
/// planned, and `capabilities.assumptions` / `capabilities.unsat_cores` are
/// already forwarded by the repair wrapper. So a partial implementation that
/// wires up cores without ever setting the flag — or sets the flag without
/// wiring up cores — is exactly the failure this catches. Whoever lands that
/// work must come here and say so.
///
/// Stated per backend rather than as a loop over a backend list, because there
/// is no such list to be exhaustive over: a new backend has to be added here by
/// hand, and the reviewer's question is then "which of the two does it declare".
#[test]
fn no_backend_declares_assumptions_or_unsat_cores_yet() {
    let dispositions = [
        (
            "small-finite-domain",
            SmallFiniteDomainBackend.capabilities(),
        ),
        (
            "small-candidate-selection",
            SmallCandidateSelectionBackend.capabilities(),
        ),
        (
            "candidate-selection-repair",
            CandidateSelectionRepairBackend::new(SmallCandidateSelectionBackend)
                .backend_capabilities(),
        ),
    ];
    for (name, capabilities) in dispositions {
        for feature in [
            CapabilityFeature::Assumptions,
            CapabilityFeature::UnsatCores,
        ] {
            assert!(
                !capabilities.supports_feature(feature),
                "{name} declares {feature:?}; if that is now true, the explanation \
                 path must be implemented and this law updated in the same change"
            );
        }
    }
}
