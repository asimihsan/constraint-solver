// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact repair-scope evidence laws.

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use constraint_solver_core::{
    CpAssignment, EntityId, RepairAssignment, RepairScopeReport, RepairSubproblem,
};

#[test]
fn scope_report_uses_validated_subproblem_not_requested_neighborhood_shape() {
    let subproblem = RepairSubproblem::new(
        "compound-repair",
        vec![EntityId::from("domain:a"), EntityId::from("domain:b")],
        normalized_score(0, 0),
    )
    .with_decision_entities(vec![
        EntityId::from("decision:a"),
        EntityId::from("decision:b"),
        EntityId::from("decision:route"),
    ])
    .with_frozen_entities(vec![EntityId::from("domain:context")])
    .with_frozen_assignment(RepairAssignment::FiniteDomain(CpAssignment::default()));

    let report = RepairScopeReport::from_subproblem(&subproblem);

    assert_eq!(
        report.free_entities(),
        &[EntityId::from("domain:a"), EntityId::from("domain:b")]
    );
    assert_eq!(
        report.decision_entities(),
        &[
            EntityId::from("decision:a"),
            EntityId::from("decision:b"),
            EntityId::from("decision:route"),
        ]
    );
    assert_eq!(
        report.frozen_entities(),
        &[EntityId::from("domain:context")]
    );
    assert!(report.has_frozen_assignment());
}

#[test]
fn ordinary_scope_defaults_decision_entities_to_free_entities() {
    let subproblem = RepairSubproblem::new(
        "ordinary-repair",
        vec![EntityId::from("domain:focus")],
        normalized_score(0, 0),
    );

    let report = RepairScopeReport::from_subproblem(&subproblem);

    assert_eq!(report.free_entities(), report.decision_entities());
    assert_eq!(report.frozen_entities(), []);
    assert!(!report.has_frozen_assignment());
}
