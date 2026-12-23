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

//! Solver-owned repair assembly contract tests.

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use constraint_solver_core::{
    CandidateConflict, CandidateRef, CandidateSelectionAssignment, CandidateSelectionRepairBackend,
    CpSolveBudget, EntityId, FeatureKey, ModelBuilder, NeighborhoodScope,
    REPAIR_ASSEMBLY_REPORT_SCHEMA_VERSION, RegionKey, RepairAssemblyProblem, RepairAssemblyReport,
    RepairAssignment, RepairBackend as _, RepairEvidence, RepairMode, RepairModel, RepairModelKind,
    RepairResult, SmallCandidateSelectionBackend, SourceLabel,
};

#[path = "support/serde_json_helpers.rs"]
pub mod serde_json_helpers;

use serde_json_helpers::remove_required_object_key;

const LABEL: &str = "label:alpha";
const ROUTE: &str = "route:alpha";
const CONTEXT: &str = "context:diagram-boundary";
const LABEL_NORTH: &str = "label:north";
const LABEL_SOUTH: &str = "label:south";
const ROUTE_DIRECT: &str = "route:direct";
const ROUTE_DETOUR: &str = "route:detour";
const ROUTE_WIDE: &str = "route:wide";
const ROUTE_ARC: &str = "route:arc";

fn candidate(item: &str, candidate: &str) -> CandidateRef {
    CandidateRef::new(item, candidate)
}

fn diagram_scope() -> NeighborhoodScope {
    NeighborhoodScope::new(
        "diagram-placement-route-neighborhood",
        vec![EntityId::from(LABEL), EntityId::from(ROUTE)],
    )
    .with_selector_id("selector:label-route-conflict")
    .with_frozen_entities(vec![EntityId::from(CONTEXT)])
    .with_dirty_regions(vec![RegionKey::from("region:label-route-corridor")])
    .with_reason("label placement and route option conflict")
    .with_source_label("placement-options:domain-generated")
    .with_source_label("route-options:domain-generated-manhattan")
}

#[test]
fn assembles_coupled_placement_and_route_repair_subproblem() {
    let domain = DiagramAssemblyDomain::new(RouteOptionSet::Default);
    let assembly = domain.assemble_repair(diagram_scope(), DiagramAssemblyDomain::current_score());

    assert_eq!(
        assembly.subproblem.free_entities,
        vec![EntityId::from(LABEL), EntityId::from(ROUTE)]
    );
    assert_eq!(
        assembly.subproblem.frozen_entities,
        vec![EntityId::from(CONTEXT)]
    );
    let mode: constraint_solver_model::RepairMode = assembly.subproblem.mode;
    assert_eq!(
        mode,
        RepairMode::BoundedImprovement,
        "the assembly carries the producer's requested improvement intent"
    );
    assert_eq!(
        assembly.subproblem.budget,
        CpSolveBudget::assignment_limit(32)
    );
    assert!(assembly.subproblem.frozen_assignment.is_some());
    let model_kind: Option<constraint_solver_model::RepairModelKind> = assembly.report.model_kind;
    assert_eq!(
        model_kind,
        Some(RepairModelKind::CandidateSelection),
        "the retained model kind describes the assembled choice model"
    );
    assert!(
        assembly
            .report
            .evidence
            .contains(&RepairEvidence::SourceLabel {
                label: SourceLabel::from("route-options:domain-generated-manhattan"),
            })
    );
    assert!(
        assembly
            .report
            .evidence
            .contains(&RepairEvidence::RepairCandidate {
                item: EntityId::from(ROUTE),
                candidate: EntityId::from(ROUTE_DIRECT),
            })
    );
    assert!(
        !assembly
            .subproblem
            .evidence
            .contains(&RepairEvidence::RepairCandidate {
                item: EntityId::from(ROUTE),
                candidate: EntityId::from(ROUTE_DIRECT),
            })
    );
    assert!(assembly.report.has_frozen_assignment);

    let Some(RepairModel::CandidateSelection(problem)) = &assembly.subproblem.model else {
        panic!("expected candidate-selection repair model");
    };
    assert_eq!(problem.items.len(), 2);
    assert!(
        problem
            .items
            .iter()
            .any(|item| item.id == EntityId::from(LABEL))
    );
    assert!(
        problem
            .items
            .iter()
            .any(|item| item.id == EntityId::from(ROUTE))
    );
    assert!(problem.conflicts.contains(&CandidateConflict::new(
        candidate(LABEL, LABEL_NORTH),
        candidate(ROUTE, ROUTE_DIRECT),
    )));
    assert!(problem.costs.iter().any(|cost| {
        cost.feature == FeatureKey::from("feature:label-placement-cost")
            && cost.candidate == candidate(LABEL, LABEL_SOUTH)
    }));
    assert!(problem.costs.iter().any(|cost| {
        cost.feature == FeatureKey::from("feature:route-option-cost")
            && cost.candidate == candidate(ROUTE, ROUTE_DETOUR)
    }));
}

#[test]
fn generated_option_sets_can_change_without_changing_assembly_path() {
    let default_assembly = DiagramAssemblyDomain::new(RouteOptionSet::Default)
        .assemble_repair(diagram_scope(), normalized_score(0, 0));
    let alternate_assembly = DiagramAssemblyDomain::new(RouteOptionSet::Alternate)
        .assemble_repair(diagram_scope(), normalized_score(0, 0));

    let default_routes = route_candidates(&default_assembly);
    let alternate_routes = route_candidates(&alternate_assembly);

    assert_eq!(
        default_routes,
        vec![EntityId::from(ROUTE_DETOUR), EntityId::from(ROUTE_DIRECT)]
    );
    assert_eq!(
        alternate_routes,
        vec![EntityId::from(ROUTE_ARC), EntityId::from(ROUTE_WIDE)]
    );
    assert_eq!(
        default_assembly.report.scope.name,
        alternate_assembly.report.scope.name
    );
    assert_ne!(
        default_assembly.report.evidence,
        alternate_assembly.report.evidence
    );
    assert!(
        default_assembly
            .report
            .evidence
            .contains(&RepairEvidence::RepairCandidate {
                item: EntityId::from(ROUTE),
                candidate: EntityId::from(ROUTE_DIRECT),
            })
    );
    assert!(
        alternate_assembly
            .report
            .evidence
            .contains(&RepairEvidence::RepairCandidate {
                item: EntityId::from(ROUTE),
                candidate: EntityId::from(ROUTE_WIDE),
            })
    );
}

#[test]
fn assembled_repair_runs_through_candidate_selection_backend() {
    let assembly = DiagramAssemblyDomain::new(RouteOptionSet::Default)
        .assemble_repair(diagram_scope(), normalized_score(0, 0));
    let backend = CandidateSelectionRepairBackend::new(SmallCandidateSelectionBackend);

    let result = backend.repair(&assembly.subproblem);

    let RepairResult::Repaired {
        evidence,
        assignment,
        ..
    } = result
    else {
        panic!("expected repaired assignment");
    };
    assert!(evidence.contains(&RepairEvidence::RepairAssembly {
        name: "diagram-placement-route-neighborhood".to_owned(),
    }));
    assert!(evidence.contains(&RepairEvidence::SourceLabel {
        label: SourceLabel::from("placement-options:domain-generated"),
    }));
    let RepairAssignment::CandidateSelection(repair_assignment) = assignment else {
        panic!("expected candidate-selection assignment");
    };
    assert_eq!(
        repair_assignment.get(LABEL),
        Some(&EntityId::from(LABEL_NORTH))
    );
    assert_eq!(
        repair_assignment.get(ROUTE),
        Some(&EntityId::from(ROUTE_DETOUR))
    );
}

#[test]
fn repair_assembly_report_requires_decision_entities_schema_evidence() {
    let assembly = DiagramAssemblyDomain::new(RouteOptionSet::Default)
        .assemble_repair(diagram_scope(), normalized_score(0, 0));
    assert_eq!(
        assembly.report.decision_entities,
        vec![EntityId::from(LABEL), EntityId::from(ROUTE)]
    );
    assert_eq!(
        assembly.report.schema_version,
        REPAIR_ASSEMBLY_REPORT_SCHEMA_VERSION
    );

    let Ok(report_value) = serde_json::to_value(&assembly.report) else {
        panic!("repair assembly report should serialize");
    };
    let Ok(roundtrip) = serde_json::from_value::<RepairAssemblyReport>(report_value.clone()) else {
        panic!("repair assembly report should round-trip");
    };
    assert_eq!(roundtrip, assembly.report);

    let mut stale_report = report_value;
    assert!(remove_required_object_key(
        &mut stale_report,
        "decision_entities"
    ));

    let Err(error) = serde_json::from_value::<RepairAssemblyReport>(stale_report) else {
        panic!("stale report without decision entities should not deserialize");
    };

    assert!(
        error.to_string().contains("decision_entities"),
        "missing decision entity evidence should be explicit: {error}"
    );

    let mut stale_version = serde_json::to_value(&assembly.report).expect("report JSON");
    stale_version["schema_version"] = serde_json::json!(REPAIR_ASSEMBLY_REPORT_SCHEMA_VERSION - 1);
    let Err(stale_version_error) = serde_json::from_value::<RepairAssemblyReport>(stale_version)
    else {
        panic!("stale report schema should not deserialize");
    };
    assert!(
        stale_version_error
            .to_string()
            .contains("unsupported repair assembly report schema")
    );

    let mut old_budget = serde_json::to_value(&assembly.report).expect("report JSON");
    old_budget["budget"] = serde_json::json!({"SearchCycleLimit": 32_u64});
    let Err(old_budget_error) = serde_json::from_value::<RepairAssemblyReport>(old_budget) else {
        panic!("retired budget shape should not deserialize");
    };
    assert!(
        old_budget_error.to_string().contains("invalid type")
            || old_budget_error.to_string().contains("expected")
    );
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RouteOptionSet {
    Default,
    Alternate,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DiagramAssemblyDomain {
    selected: CandidateSelectionAssignment,
    route_options: RouteOptionSet,
}

impl DiagramAssemblyDomain {
    fn new(route_options: RouteOptionSet) -> Self {
        let mut selected = CandidateSelectionAssignment::default();
        selected.insert(EntityId::from(LABEL), EntityId::from(LABEL_NORTH));
        selected.insert(EntityId::from(ROUTE), EntityId::from(ROUTE_DIRECT));
        selected.insert(EntityId::from(CONTEXT), EntityId::from("context:stable"));
        Self {
            selected,
            route_options,
        }
    }

    fn repair_model(&self) -> RepairModel {
        let mut builder = ModelBuilder::new("diagram-placement-route-repair");
        builder
            .add_choice_item(LABEL, [LABEL_NORTH, LABEL_SOUTH])
            .add_choice_item(ROUTE, self.route_candidates())
            .add_exact_one(LABEL)
            .add_exact_one(ROUTE)
            .add_candidate_cost(
                candidate(LABEL, LABEL_NORTH),
                "feature:label-placement-cost",
                1,
                0,
                "domain-generated label placement option",
            )
            .add_candidate_cost(
                candidate(LABEL, LABEL_SOUTH),
                "feature:label-placement-cost",
                1,
                3,
                "domain-generated alternate label placement option",
            );
        for (route, cost) in self.route_costs() {
            builder.add_candidate_cost(
                candidate(ROUTE, route),
                "feature:route-option-cost",
                1,
                cost,
                "domain-generated route option cost",
            );
        }
        if self.route_options == RouteOptionSet::Default {
            builder.add_forbidden_pair(
                candidate(LABEL, LABEL_NORTH),
                candidate(ROUTE, ROUTE_DIRECT),
            );
        }
        let Ok(model) = builder.finish() else {
            panic!("expected generated repair IR to validate");
        };
        let Ok(repair_model) = RepairModel::candidate_selection_from_model_ir(&model) else {
            panic!("expected generated repair IR to lower");
        };
        repair_model
    }

    fn current_score() -> constraint_solver_core::EvaluatedScore {
        normalized_score(1, 0)
    }

    fn route_candidates(&self) -> Vec<&'static str> {
        match self.route_options {
            RouteOptionSet::Default => vec![ROUTE_DIRECT, ROUTE_DETOUR],
            RouteOptionSet::Alternate => vec![ROUTE_WIDE, ROUTE_ARC],
        }
    }

    fn route_costs(&self) -> Vec<(&'static str, i64)> {
        match self.route_options {
            RouteOptionSet::Default => vec![(ROUTE_DIRECT, 0), (ROUTE_DETOUR, 1)],
            RouteOptionSet::Alternate => vec![(ROUTE_WIDE, 0), (ROUTE_ARC, 2)],
        }
    }
}

impl RepairAssemblyProblem for DiagramAssemblyDomain {
    fn build_repair_model(&self, _scope: &NeighborhoodScope) -> Option<RepairModel> {
        Some(self.repair_model())
    }

    fn frozen_assignment(&self, _scope: &NeighborhoodScope) -> Option<RepairAssignment> {
        Some(RepairAssignment::CandidateSelection(self.selected.clone()))
    }

    fn repair_mode(&self, _scope: &NeighborhoodScope) -> RepairMode {
        RepairMode::BoundedImprovement
    }

    fn repair_budget(&self, _scope: &NeighborhoodScope) -> CpSolveBudget {
        CpSolveBudget::assignment_limit(32)
    }

    fn repair_evidence(&self, _scope: &NeighborhoodScope) -> Vec<RepairEvidence> {
        vec![RepairEvidence::domain_label(
            "fixture:diagram-lns-repair-assembly",
        )]
    }
}

fn route_candidates(assembly: &constraint_solver_core::RepairAssembly) -> Vec<EntityId> {
    let Some(RepairModel::CandidateSelection(problem)) = &assembly.subproblem.model else {
        panic!("expected candidate-selection model");
    };
    let Some(route_item) = problem
        .items
        .iter()
        .find(|item| item.id == EntityId::from(ROUTE))
    else {
        panic!("expected route item");
    };
    route_item
        .candidates
        .iter()
        .map(|candidate| candidate.id.clone())
        .collect()
}
