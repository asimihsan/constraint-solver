// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Scoped candidate-selection repair assembly contract tests.

#![allow(
    clippy::missing_assert_message,
    clippy::panic,
    dead_code,
    unreachable_pub,
    reason = "Contract tests group assertions by named acceptance-criterion helpers."
)]

use constraint_solver_core::{
    CandidateConflict, CandidateCostSource, CandidateSelectionAssignment,
    CandidateSelectionProblem, CandidateSelectionRepairAssemblyError,
    CandidateSelectionRepairBackend, CandidateSelectionRepairValidationFailure, CpSolveBudget,
    EntityId, FeatureKey, LnsProblem as _, LnsRepairBuildFailureKind, NeighborhoodScope, RegionKey,
    RepairAssignment, RepairBackend as _, RepairBatchBackend as _, RepairEvidence, RepairMode,
    RepairPoolStatus, RepairSubproblem, SmallCandidateSelectionBackend, SourceLabel,
};

use super::candidate_repair_assembly::*;

#[test]
fn bon_facade_scopes_candidate_repair_against_frozen_reference() {
    let assembly = assemble(full_problem(), reference_assignment(), diagram_scope())
        .validate()
        .expect("scoped candidate-selection validation should succeed")
        .assemble(current_score_fixture());

    assert_subproblem_scope(&assembly.subproblem);
    assert_scoped_candidate_problem(scoped_problem(&assembly.subproblem));
    assert_assembly_report_evidence(&assembly.report.evidence);
}

fn assert_subproblem_scope(subproblem: &RepairSubproblem) {
    assert_eq!(subproblem.mode, RepairMode::BoundedImprovement);
    assert_eq!(subproblem.budget, CpSolveBudget::assignment_limit(32));
    assert_eq!(
        subproblem.free_entities,
        vec![EntityId::from(LABEL), EntityId::from(ROUTE)],
    );
    assert_eq!(subproblem.frozen_entities, vec![EntityId::from(CONTEXT)],);
    assert!(subproblem.evidence.contains(&RepairEvidence::Selector {
        id: "selector:label-route-frozen-context".into(),
    }));
    assert!(subproblem.evidence.contains(&RepairEvidence::DirtyRegion {
        region: RegionKey::from("region:label-route-corridor"),
    }));
    assert!(subproblem.evidence.contains(&RepairEvidence::SourceLabel {
        label: SourceLabel::from("route-options:domain-generated-manhattan"),
    }));
    assert!(subproblem.evidence.contains(&RepairEvidence::domain_label(
        "fixture:scoped-candidate-repair"
    )));
    assert!(subproblem.evidence.contains(
        &RepairEvidence::CandidateSelectionFrozenConflictPrunedCandidateCount { count: 1 }
    ));
    assert!(
        subproblem.evidence.contains(
            &RepairEvidence::CandidateSelectionFrozenConflictPrunedPairCount { count: 1 }
        )
    );
    assert!(!subproblem.evidence.contains(
        &RepairEvidence::CandidateSelectionFrozenConflictPruned {
            pruned: reference(ROUTE, ROUTE_DETOUR),
            frozen: reference(CONTEXT, CONTEXT_STABLE),
        }
    ));

    let Some(RepairAssignment::CandidateSelection(frozen_assignment)) =
        subproblem.frozen_assignment.as_ref()
    else {
        panic!("expected candidate-selection frozen assignment");
    };
    assert_eq!(
        frozen_assignment.get(CONTEXT),
        Some(&EntityId::from(CONTEXT_STABLE))
    );
}

fn assert_scoped_candidate_problem(problem: &CandidateSelectionProblem) {
    assert_eq!(problem.name, "diagram-placement-route-full");
    assert_eq!(problem.items.len(), 2);
    assert_eq!(
        candidate_ids(problem, LABEL),
        vec![EntityId::from(LABEL_NORTH), EntityId::from(LABEL_SOUTH)]
    );
    assert_eq!(
        candidate_ids(problem, ROUTE),
        vec![EntityId::from(ROUTE_DIRECT)]
    );
    assert!(problem.conflicts.contains(&CandidateConflict::new(
        reference(LABEL, LABEL_NORTH),
        reference(ROUTE, ROUTE_DIRECT),
    )));
    assert!(problem.costs.iter().any(|cost| {
        cost.feature == FeatureKey::from("feature:label-placement")
            && cost.candidate == reference(LABEL, LABEL_SOUTH)
    }));
    assert!(problem.costs.iter().any(|cost| {
        cost.feature == FeatureKey::from("feature:route-choice")
            && cost.candidate == reference(ROUTE, ROUTE_DIRECT)
    }));
    assert!(
        !problem
            .costs
            .iter()
            .any(|cost| cost.candidate == reference(ROUTE, ROUTE_DETOUR))
    );
    let Some(projected_label_context) = problem.costs.iter().find(|cost| {
        cost.feature == FeatureKey::from("feature:label-context-pair")
            && cost.candidate == reference(LABEL, LABEL_SOUTH)
    }) else {
        panic!("free/frozen tuple cost should project to the free candidate");
    };
    assert_eq!(projected_label_context.value, -4);
    assert_eq!(
        projected_label_context.sources,
        vec![CandidateCostSource::new("fixture:scoped-candidate-repair")]
    );

    assert_eq!(problem.tuple_costs.len(), 1);
    let scoped_tuple = &problem.tuple_costs[0];
    assert_eq!(
        scoped_tuple.feature,
        FeatureKey::from("feature:label-route-pair")
    );
    assert_eq!(
        scoped_tuple.candidates,
        vec![
            reference(LABEL, LABEL_SOUTH),
            reference(ROUTE, ROUTE_DIRECT)
        ]
    );
    assert!(
        !problem
            .tuple_costs
            .iter()
            .any(|cost| cost.feature == FeatureKey::from("feature:pruned-pair"))
    );
}

fn assert_assembly_report_evidence(evidence: &[RepairEvidence]) {
    assert!(
        evidence.contains(&RepairEvidence::CandidateSelectionRepairSourceModel {
            name: "diagram-placement-route-full".to_owned(),
        })
    );
    assert!(evidence.contains(&RepairEvidence::ScopedCandidateSelectionItemCount { count: 2 }));
    assert!(
        evidence.contains(&RepairEvidence::ScopedCandidateSelectionCandidateCount { count: 3 })
    );
    assert!(evidence.contains(&RepairEvidence::ScopedCandidateSelectionConflictCount { count: 1 }));
    assert!(evidence.contains(&RepairEvidence::ScopedCandidateSelectionCostCount { count: 4 }));
    assert!(
        evidence.contains(&RepairEvidence::ScopedCandidateSelectionTupleCostCount { count: 1 })
    );
    assert!(
        evidence.contains(&RepairEvidence::FrozenCandidateSelectionAssignmentCount { count: 1 })
    );
    assert!(
        evidence.contains(&RepairEvidence::CandidateSelectionFrozenConflictPruned {
            pruned: reference(ROUTE, ROUTE_DETOUR),
            frozen: reference(CONTEXT, CONTEXT_STABLE),
        })
    );
}

#[test]
fn validation_transition_exposes_typed_domain_callback_context() {
    let route_validator =
        |context: constraint_solver_core::CandidateSelectionRepairValidationContext<'_>| {
            assert_eq!(context.full_problem().items.len(), 3);
            assert_eq!(context.scope().free_entities.len(), 2);
            assert_eq!(context.scoped_problem().items.len(), 2);
            assert_eq!(
                context.frozen_assignment().get(CONTEXT),
                Some(&EntityId::from(CONTEXT_STABLE))
            );
            if context
                .frozen_conflict_pruning()
                .frozen_blocker_count_for(&reference(ROUTE, ROUTE_DETOUR))
                > 0
            {
                Ok(())
            } else {
                Err(CandidateSelectionRepairValidationFailure::new(
                    "validator:expected-route-pruning",
                )
                .with_entities(vec![EntityId::from(ROUTE)])
                .with_candidate_refs(vec![reference(ROUTE, ROUTE_DETOUR)])
                .with_severity(7))
            }
        };

    let validated = assemble(full_problem(), reference_assignment(), diagram_scope())
        .validate_with_validators(&[&route_validator])
        .expect("domain validator should accept scoped route repair");

    let pruning = validated.frozen_conflict_pruning();
    assert_eq!(
        pruning.frozen_blocker_count_for(&reference(ROUTE, ROUTE_DETOUR)),
        1
    );
    assert!(
        pruning
            .frozen_blockers_for(&reference(ROUTE, ROUTE_DETOUR))
            .any(|blocker| blocker == &reference(CONTEXT, CONTEXT_STABLE))
    );

    let rejecting_validator =
        |_context: constraint_solver_core::CandidateSelectionRepairValidationContext<'_>| {
            Err(
                CandidateSelectionRepairValidationFailure::new("validator:geometry-metadata")
                    .with_entities(vec![EntityId::from(ROUTE)]),
            )
        };

    assert_eq!(
        assemble(full_problem(), reference_assignment(), diagram_scope())
            .validate_with_validators(&[&rejecting_validator])
            .expect_err("domain validator should fail closed"),
        CandidateSelectionRepairAssemblyError::DomainValidation {
            failure: CandidateSelectionRepairValidationFailure::new("validator:geometry-metadata",)
                .with_entities(vec![EntityId::from(ROUTE)]),
        }
    );
}

#[test]
fn scoped_repair_runs_without_selecting_frozen_context_conflict() {
    let subproblem = ScopedCandidateDomain::new()
        .build_repair_subproblem(&diagram_scope())
        .expect("scoped repair assembly should build");
    let backend = CandidateSelectionRepairBackend::new(SmallCandidateSelectionBackend);
    let batch = backend.repair_batch(&subproblem);
    let pool = batch
        .pool_report()
        .expect("scoped candidate repair batch should carry pool evidence");

    assert_eq!(subproblem.repair_pool.max_candidate_count(), 8);
    assert_eq!(pool.status, RepairPoolStatus::Exhausted);
    assert_eq!(pool.requested_candidate_count, 8);
    assert_eq!(pool.returned_candidate_count, 1);

    let constraint_solver_core::RepairResult::Repaired {
        assignment: repair_assignment,
        ..
    } = backend.repair(&subproblem)
    else {
        panic!("expected scoped candidate repair to produce an assignment");
    };
    let RepairAssignment::CandidateSelection(assignment) = repair_assignment else {
        panic!("expected candidate-selection assignment");
    };

    assert_eq!(assignment.get(ROUTE), Some(&EntityId::from(ROUTE_DIRECT)));
    assert_ne!(assignment.get(ROUTE), Some(&EntityId::from(ROUTE_DETOUR)));
    assert_eq!(assignment.get(CONTEXT), None);
}

#[test]
fn scoped_assembly_fails_closed_for_invalid_scope_and_reference_choices() {
    assert_eq!(
        assemble(
            full_problem(),
            reference_assignment(),
            NeighborhoodScope::new("empty-free-scope", Vec::new())
        )
        .validate()
        .expect_err("empty free scope should fail"),
        CandidateSelectionRepairAssemblyError::EmptyFreeScope,
    );
    assert_eq!(
        assemble(
            full_problem(),
            reference_assignment(),
            NeighborhoodScope::new("missing-free", vec![EntityId::from(MISSING)])
        )
        .validate()
        .expect_err("missing free item should fail"),
        CandidateSelectionRepairAssemblyError::MissingFreeItem {
            item: EntityId::from(MISSING),
        }
    );
    assert_eq!(
        assemble(
            full_problem(),
            reference_assignment(),
            NeighborhoodScope::new(
                "duplicate-free",
                vec![EntityId::from(LABEL), EntityId::from(LABEL)]
            )
        )
        .validate()
        .expect_err("duplicate free item should fail"),
        CandidateSelectionRepairAssemblyError::DuplicateFreeItem {
            item: EntityId::from(LABEL),
        }
    );
    assert_eq!(
        assemble(
            full_problem(),
            reference_assignment(),
            diagram_scope().with_frozen_entities(vec![EntityId::from(MISSING)])
        )
        .validate()
        .expect_err("missing frozen item should fail"),
        CandidateSelectionRepairAssemblyError::MissingFrozenItem {
            item: EntityId::from(MISSING),
        }
    );
    assert_eq!(
        assemble(
            full_problem(),
            reference_assignment(),
            diagram_scope()
                .with_frozen_entities(vec![EntityId::from(CONTEXT), EntityId::from(CONTEXT)])
        )
        .validate()
        .expect_err("duplicate frozen item should fail"),
        CandidateSelectionRepairAssemblyError::DuplicateFrozenItem {
            item: EntityId::from(CONTEXT),
        }
    );
    assert_eq!(
        assemble(
            full_problem(),
            reference_assignment(),
            NeighborhoodScope::new("free-frozen-overlap", vec![EntityId::from(LABEL)])
                .with_frozen_entities(vec![EntityId::from(LABEL)])
        )
        .validate()
        .expect_err("free/frozen overlap should fail"),
        CandidateSelectionRepairAssemblyError::FreeFrozenScopeOverlap {
            item: EntityId::from(LABEL),
        }
    );
    assert_eq!(
        assemble(
            full_problem(),
            CandidateSelectionAssignment::default(),
            diagram_scope()
        )
        .validate()
        .expect_err("missing frozen reference choice should fail"),
        CandidateSelectionRepairAssemblyError::MissingFrozenAssignment {
            item: EntityId::from(CONTEXT),
        }
    );

    let mut invalid_reference = reference_assignment();
    invalid_reference.insert(EntityId::from(CONTEXT), EntityId::from("candidate:missing"));
    assert_eq!(
        assemble(full_problem(), invalid_reference, diagram_scope())
            .validate()
            .expect_err("missing frozen reference candidate should fail"),
        CandidateSelectionRepairAssemblyError::MissingFrozenCandidate {
            item: EntityId::from(CONTEXT),
            candidate: EntityId::from("candidate:missing"),
        }
    );
}

#[test]
fn assembly_errors_convert_to_lns_failures_with_typed_evidence() {
    let mut invalid_reference = reference_assignment();
    invalid_reference.insert(EntityId::from(CONTEXT), EntityId::from("candidate:missing"));
    let missing_candidate_failure = assemble(full_problem(), invalid_reference, diagram_scope())
        .validate()
        .expect_err("missing frozen candidate should fail")
        .into_lns_build_failure();
    assert_eq!(
        missing_candidate_failure.kind(),
        LnsRepairBuildFailureKind::InvalidReferenceAssignment
    );
    let expected_missing_candidate =
        CandidateSelectionRepairAssemblyError::MissingFrozenCandidate {
            item: EntityId::from(CONTEXT),
            candidate: EntityId::from("candidate:missing"),
        };
    let expected_missing_candidate_operands =
        serde_json::to_value(&expected_missing_candidate).expect("cause serializes");
    assert_eq!(
        missing_candidate_failure.evidence().operands(),
        Some(&expected_missing_candidate_operands)
    );

    let empty_scope_failure = assemble(
        full_problem(),
        reference_assignment(),
        NeighborhoodScope::new("empty-free-scope", Vec::new()),
    )
    .validate()
    .expect_err("empty free scope should fail")
    .into_lns_build_failure();
    assert_eq!(
        empty_scope_failure.kind(),
        LnsRepairBuildFailureKind::InvalidNeighborhood
    );
    let expected_empty_scope =
        serde_json::to_value(CandidateSelectionRepairAssemblyError::EmptyFreeScope)
            .expect("cause serializes");
    assert_eq!(
        empty_scope_failure.evidence().operands(),
        Some(&expected_empty_scope)
    );

    let rejecting_validator =
        |_context: constraint_solver_core::CandidateSelectionRepairValidationContext<'_>| {
            Err(
                CandidateSelectionRepairValidationFailure::new("validator:geometry-metadata")
                    .with_entities(vec![EntityId::from(ROUTE)])
                    .with_candidate_refs(vec![reference(ROUTE, ROUTE_DETOUR)])
                    .with_severity(7),
            )
        };
    let domain_validation_failure =
        assemble(full_problem(), reference_assignment(), diagram_scope())
            .validate_with_validators(&[&rejecting_validator])
            .expect_err("domain validator should fail closed")
            .into_lns_build_failure();
    assert_eq!(
        domain_validation_failure.kind(),
        LnsRepairBuildFailureKind::DomainValidation
    );
    let expected_domain_validation = CandidateSelectionRepairAssemblyError::DomainValidation {
        failure: CandidateSelectionRepairValidationFailure::new("validator:geometry-metadata")
            .with_entities(vec![EntityId::from(ROUTE)])
            .with_candidate_refs(vec![reference(ROUTE, ROUTE_DETOUR)])
            .with_severity(7),
    };
    let expected_domain_validation_operands =
        serde_json::to_value(&expected_domain_validation).expect("cause serializes");
    assert_eq!(
        domain_validation_failure.evidence().operands(),
        Some(&expected_domain_validation_operands)
    );
}
