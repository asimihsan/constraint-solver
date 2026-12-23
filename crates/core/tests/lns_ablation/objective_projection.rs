// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Ablation objective projection validation contracts.

use super::*;
use constraint_solver_core::{
    LnsAblationObjectiveProjectionError, LnsAblationOwnedObjectiveDeltaRow, LnsAblationSkipReason,
    LnsOperatorId, LnsProposalDecisionIdentity, LnsProposalOriginToken, ObjectiveOwnerKey,
};

#[test]
fn stale_schema_and_non_applicable_rows_reject_objective_payloads() {
    let mut stale = exact_cp_row(71);
    stale.schema_version = LNS_ABLATION_RUN_RECORD_SCHEMA_VERSION - 1;
    assert!(matches!(
        stale.validate_owned_objective_deltas(None),
        Err(LnsAblationObjectiveProjectionError::UnsupportedVersion { .. })
    ));

    let mut absent = LnsAblationRunRecord::not_applicable(
        run(71, "absent", FIXTURE),
        FIXTURE,
        LnsAblationMode::LocalSearchOnly,
        COMPARISON_BUDGET,
        LANE_CHECKER,
        LnsAblationSkipReason::LocalSearchModelUnavailable,
    );
    absent.owned_objective_deltas.push(forged_row());
    assert_eq!(
        absent.validate_owned_objective_deltas(None),
        Err(LnsAblationObjectiveProjectionError::DeltasNotApplicable)
    );
}

#[test]
fn malformed_multi_proposal_rows_require_canonical_unique_source_joins() {
    let mut row = lane_lns_row(
        73,
        LnsAblationMode::CpLns {
            neighborhoods: LnsAblationNeighborhoodSet::One,
            destroy_size: None,
        },
        SingleLaneSelector::default(),
    );
    let forged = forged_row();
    row.owned_objective_deltas = vec![forged.clone(), forged];
    assert_eq!(
        row.validate_owned_objective_deltas(None),
        Err(LnsAblationObjectiveProjectionError::NonCanonicalRows)
    );
}

fn forged_row() -> LnsAblationOwnedObjectiveDeltaRow {
    let origin = LnsProposalOriginToken {
        outer_iteration: 0,
        execution: constraint_solver_core::LnsDecisionExecutionContext::Ordinary,
        phase_instance_ordinal: None,
        trajectory_ordinal: None,
        step_decision_ordinal: 0,
        proposal_ordinal: 0,
        candidate_id: "candidate:forged".into(),
        assignment_fingerprint: "assignment:forged".into(),
        repair_pool_rank: 0,
        neighborhood_candidate_id: "neighborhood:forged".into(),
        producing_operator_visit: None,
        domain_evidence: Vec::new(),
    };
    LnsAblationOwnedObjectiveDeltaRow {
        run_id: "run:forged".into(),
        proposal: LnsProposalDecisionIdentity::from_origin("run:forged", &origin),
        component_id: "hard".into(),
        delta: -1,
        matched_owners: vec![ObjectiveOwnerKey::CanonicalAction(LnsOperatorId::from(
            "operator:forged",
        ))],
    }
}
