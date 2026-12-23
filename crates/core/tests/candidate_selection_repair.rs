// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Candidate-selection repair adapter contract tests.

use std::num::NonZeroUsize;

use constraint_solver_core::{
    CandidateConflict, CandidateCost, CandidateRef, CandidateSelectionCandidate,
    CandidateSelectionItem, CandidateSelectionProblem, CandidateSelectionRepairBackend,
    CpSolveBudget, EntityId, FeatureKey, RepairAssignment, RepairBackend as _,
    RepairBatchBackend as _, RepairBatchStatus, RepairEvidence, RepairMode, RepairModel,
    RepairPoolOptions, RepairPoolStatus, RepairResult, SmallCandidateSelectionBackend,
    lns::extract_subproblem,
};
#[path = "support/candidate_selection_repair_evidence/mod.rs"]
mod candidate_selection_repair_evidence;
#[path = "support/candidate_selection_repair_suites.rs"]
mod candidate_selection_repair_suites;
#[path = "support/normalized_score.rs"]
mod normalized_score_support;
#[path = "support/out_of_scope_candidate_backend.rs"]
/// Fixture backend that deliberately reports an out-of-scope assignment.
pub mod out_of_scope_candidate_backend;
use out_of_scope_candidate_backend::OutOfScopeCandidateBackend;

const LEFT: &str = "label:left";
const RIGHT: &str = "label:right";
const LEFT_BAD: &str = "candidate:left-bad";
const LEFT_OK: &str = "candidate:left-ok";
const RIGHT_BAD: &str = "candidate:right-bad";
const RIGHT_OK: &str = "candidate:right-ok";
const FROZEN: &str = "label:frozen";
const FROZEN_STABLE: &str = "candidate:frozen-stable";
const OUTSIDE: &str = "label:outside";

#[test]
fn candidate_selection_repair_returns_candidate_assignment_and_estimate() {
    let backend = CandidateSelectionRepairBackend::new(SmallCandidateSelectionBackend);
    let capabilities = backend.capabilities();
    assert!(capabilities.candidate_selection_variables);
    assert!(!capabilities.finite_domain_variables);

    let subproblem = candidate_subproblem(feasible_problem(), 16)
        .with_mode(RepairMode::BoundedImprovement)
        .with_evidence(RepairEvidence::domain_label("fixture:label-placement"));

    let RepairResult::Repaired {
        evidence,
        assignment,
        score_estimate,
    } = backend.repair(&subproblem)
    else {
        panic!("candidate-selection repair should produce an assignment");
    };

    assert!(
        evidence.contains(&RepairEvidence::CandidateSelectionRepair {
            name: "label-repair".to_owned(),
        })
    );
    assert!(evidence.contains(&RepairEvidence::RepairMode {
        mode: RepairMode::BoundedImprovement,
    }));
    assert!(evidence.contains(&RepairEvidence::domain_label("fixture:label-placement")));
    assert_eq!(
        score_estimate.as_ref().map(|score| score.values().to_vec()),
        Some(vec![0, 2])
    );

    let RepairAssignment::CandidateSelection(candidate_assignment) = assignment else {
        panic!("candidate-selection repair should return candidate assignments");
    };
    assert_eq!(
        candidate_assignment.get(LEFT),
        Some(&EntityId::from(LEFT_OK))
    );
    assert_eq!(
        candidate_assignment.get(RIGHT),
        Some(&EntityId::from(RIGHT_BAD))
    );
}

#[test]
fn candidate_selection_repair_batch_preserves_public_selected_ids() {
    let backend = CandidateSelectionRepairBackend::new(SmallCandidateSelectionBackend);
    let subproblem =
        candidate_subproblem(feasible_problem(), 16).with_mode(RepairMode::BoundedImprovement);

    let batch = backend.repair_batch(&subproblem);

    assert_eq!(batch.status(), RepairBatchStatus::Repaired);
    let candidates = batch.candidates().expect("repaired batch has candidates");
    assert_eq!(candidates.len(), 3);
    assert_eq!(
        batch.pool_report().map(|report| report.status),
        Some(RepairPoolStatus::Exhausted)
    );
    assert_eq!(
        batch
            .pool_report()
            .map(|report| report.requested_candidate_count),
        Some(8)
    );
    let RepairAssignment::CandidateSelection(candidate_assignment) = &candidates.first.assignment
    else {
        panic!("candidate-selection batch should return candidate assignments");
    };
    assert_eq!(
        candidate_assignment.get(LEFT),
        Some(&EntityId::from(LEFT_OK))
    );
    assert_eq!(
        candidate_assignment.get(RIGHT),
        Some(&EntityId::from(RIGHT_BAD))
    );
    assert_eq!(candidates.first.repair_pool_rank, 0);
    assert_eq!(
        candidates.rest[0].repair_pool_rank, 1,
        "second returned candidate should be the next-best deterministic alternative"
    );
}

#[test]
fn candidate_selection_repair_batch_k_one_matches_single_repair() {
    let backend = CandidateSelectionRepairBackend::new(SmallCandidateSelectionBackend);
    let subproblem = candidate_subproblem(feasible_problem(), 16)
        .with_mode(RepairMode::BoundedImprovement)
        .with_repair_pool(RepairPoolOptions::one());

    let RepairResult::Repaired {
        assignment,
        score_estimate,
        ..
    } = backend.repair(&subproblem)
    else {
        panic!("single repair should produce an assignment");
    };
    let batch = backend.repair_batch(&subproblem);

    let candidates = batch.candidates().expect("batch has one candidate");
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates.first.assignment, assignment);
    assert_eq!(candidates.first.score_estimate, score_estimate);
    assert_eq!(
        batch.pool_report().map(|report| report.status),
        Some(RepairPoolStatus::SingleCandidate)
    );
    assert_eq!(candidates.first.repair_pool_rank, 0);
}

#[test]
fn candidate_selection_repair_batch_orders_top_k_by_score_then_stable_ids() {
    let backend = CandidateSelectionRepairBackend::new(SmallCandidateSelectionBackend);
    let subproblem =
        candidate_subproblem(tie_break_problem(), 16).with_repair_pool(repair_pool_up_to(2));

    let batch = backend.repair_batch(&subproblem);

    let candidates = batch.candidates().expect("top-k batch has candidates");
    assert_eq!(candidates.len(), 2);
    assert_eq!(
        batch.pool_report().map(|report| report.status),
        Some(RepairPoolStatus::Exhausted)
    );
    assert_eq!(
        selected_candidate(&candidates.first, LEFT),
        Some(EntityId::from("candidate:a"))
    );
    assert_eq!(
        selected_candidate(&candidates.rest[0], LEFT),
        Some(EntityId::from("candidate:b"))
    );
    assert!(candidates.first.assignment_fingerprint < candidates.rest[0].assignment_fingerprint);
}

#[test]
fn candidate_selection_repair_batch_marks_pool_truncated() {
    let backend = CandidateSelectionRepairBackend::new(SmallCandidateSelectionBackend);
    let subproblem =
        candidate_subproblem(feasible_problem(), 16).with_repair_pool(repair_pool_up_to(2));

    let batch = backend.repair_batch(&subproblem);

    let candidates = batch.candidates().expect("truncated batch has candidates");
    assert_eq!(candidates.len(), 2);
    let pool = batch.pool_report().expect("repaired batch has pool report");
    let status: constraint_solver_model::RepairPoolStatus = pool.status;
    assert_eq!(
        status,
        RepairPoolStatus::Truncated,
        "the real backend pool has more solutions than the requested prefix"
    );
    assert_eq!(pool.requested_candidate_count, 2);
    assert_eq!(pool.returned_candidate_count, 2);
}

#[test]
fn candidate_selection_repair_batch_reports_single_backend_pool_unsupported() {
    let backend = CandidateSelectionRepairBackend::new(OutOfScopeCandidateBackend);
    let subproblem = candidate_subproblem(feasible_problem(), 1);

    let batch = backend.repair_batch(&subproblem);

    let pool = batch
        .pool_report()
        .expect("fallback backend returns one repair");
    assert_eq!(pool.status, RepairPoolStatus::Truncated);
    assert_eq!(pool.requested_candidate_count, 8);
    assert_eq!(pool.returned_candidate_count, 1);
}

#[test]
fn candidate_selection_repair_batch_scopes_untrusted_backend_assignments() {
    let backend = CandidateSelectionRepairBackend::new(OutOfScopeCandidateBackend);
    let subproblem =
        candidate_subproblem(feasible_problem(), 1).with_mode(RepairMode::BoundedImprovement);

    let batch = backend.repair_batch(&subproblem);

    assert_eq!(batch.status(), RepairBatchStatus::Repaired);
    let candidates = batch.candidates().expect("repaired batch has candidates");
    let RepairAssignment::CandidateSelection(candidate_assignment) = &candidates.first.assignment
    else {
        panic!("candidate-selection batch should return candidate assignments");
    };
    assert_eq!(
        candidate_assignment.get(LEFT),
        Some(&EntityId::from(LEFT_OK))
    );
    assert_eq!(candidate_assignment.get(OUTSIDE), None);
    assert_eq!(candidates.first.ignored_assignment_count, 1);
    assert!(
        candidates
            .first
            .evidence
            .contains(&RepairEvidence::RepairAssignmentScoped { ignored_count: 1 })
    );
}

#[test]
fn candidate_selection_repair_maps_invalid_subproblem_to_unsupported() {
    let backend = CandidateSelectionRepairBackend::new(SmallCandidateSelectionBackend);
    let result = backend.repair(&extract_subproblem(
        "missing-model",
        vec![EntityId::from(LEFT)],
        normalized_score_support::normalized_score(0, 0),
    ));

    assert_eq!(
        result,
        RepairResult::Unsupported {
            reason: "candidate-selection repair requires a candidate-selection model".to_owned()
        }
    );
}

#[test]
fn candidate_selection_repair_maps_infeasible_and_unknown_statuses() {
    let backend = CandidateSelectionRepairBackend::new(SmallCandidateSelectionBackend);
    let infeasible = candidate_subproblem(infeasible_problem(), 16);
    let unknown = candidate_subproblem(feasible_problem(), 1);

    assert_eq!(
        backend.repair(&infeasible),
        RepairResult::Infeasible { core: Vec::new() }
    );
    assert_eq!(backend.repair(&unknown), RepairResult::Timeout);
}

#[test]
fn candidate_selection_repair_rejects_items_outside_free_entities() {
    let backend = CandidateSelectionRepairBackend::new(SmallCandidateSelectionBackend);
    let out_of_scope = candidate_subproblem(problem_with_frozen_item(), 16);

    assert_eq!(
        backend.repair(&out_of_scope),
        RepairResult::Unsupported {
            reason:
                "candidate-selection repair item label:frozen is not in the decision entity set"
                    .to_owned()
        }
    );
}

#[test]
fn local_optimality_repair_requires_optimal_backend_status() {
    let backend = CandidateSelectionRepairBackend::new(SmallCandidateSelectionBackend);
    let feasible_but_unproven =
        candidate_subproblem(feasible_problem(), 2).with_mode(RepairMode::LocalOptimalityProof);
    let optimal =
        candidate_subproblem(feasible_problem(), 16).with_mode(RepairMode::LocalOptimalityProof);

    assert_eq!(
        backend.repair(&feasible_but_unproven),
        RepairResult::Timeout
    );
    assert!(matches!(
        backend.repair(&optimal),
        RepairResult::Repaired { .. }
    ));
}

#[test]
fn repair_assignment_scopes_candidate_choices_to_free_entities() {
    let backend = CandidateSelectionRepairBackend::new(SmallCandidateSelectionBackend);
    let subproblem = candidate_subproblem(feasible_problem(), 16);
    let RepairResult::Repaired { assignment, .. } = backend.repair(&subproblem) else {
        panic!("candidate-selection repair should produce an assignment");
    };

    let scoped = assignment.scoped_to_entities(&[EntityId::from(LEFT)]);

    assert_eq!(scoped.ignored_assignment_count, 1);
    let RepairAssignment::CandidateSelection(scoped_candidates) = scoped.assignment else {
        panic!("scoped candidate repair should stay candidate-selection shaped");
    };
    assert_eq!(scoped_candidates.choices.len(), 1);
    assert_eq!(scoped_candidates.get(LEFT), Some(&EntityId::from(LEFT_OK)));
    assert_eq!(scoped_candidates.get(RIGHT), None);
}

fn candidate_subproblem(
    problem: CandidateSelectionProblem,
    assignment_limit: u64,
) -> constraint_solver_core::RepairSubproblem {
    extract_subproblem(
        "label-repair",
        vec![EntityId::from(LEFT), EntityId::from(RIGHT)],
        normalized_score_support::normalized_score(1, 0),
    )
    .with_mode(RepairMode::Feasibility)
    .with_budget(CpSolveBudget::assignment_limit(assignment_limit))
    .with_model(RepairModel::CandidateSelection(problem))
}

const fn repair_pool_up_to(max_candidate_count: usize) -> RepairPoolOptions {
    let requested_max = match NonZeroUsize::new(max_candidate_count) {
        Some(non_zero_max) => non_zero_max,
        None => NonZeroUsize::MIN,
    };
    RepairPoolOptions::up_to(requested_max)
}

fn selected_candidate(
    candidate: &constraint_solver_core::RepairCandidate,
    item: &str,
) -> Option<EntityId> {
    match &candidate.assignment {
        RepairAssignment::CandidateSelection(assignment) => assignment.get(item).cloned(),
        RepairAssignment::FiniteDomain(_) => None,
    }
}

fn feasible_problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("label-placement-repair")
        .with_item(CandidateSelectionItem::new(
            LEFT,
            vec![
                CandidateSelectionCandidate::new(LEFT_BAD),
                CandidateSelectionCandidate::new(LEFT_OK),
            ],
        ))
        .with_item(CandidateSelectionItem::new(
            RIGHT,
            vec![
                CandidateSelectionCandidate::new(RIGHT_BAD),
                CandidateSelectionCandidate::new(RIGHT_OK),
            ],
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new(LEFT, LEFT_BAD),
            CandidateRef::new(RIGHT, RIGHT_BAD),
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new(LEFT, LEFT_BAD),
            FeatureKey::from("left-preference"),
            1,
            0,
            "left preferred candidate",
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new(LEFT, LEFT_OK),
            FeatureKey::from("left-detour"),
            1,
            2,
            "left detour candidate",
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new(RIGHT, RIGHT_BAD),
            FeatureKey::from("right-preference"),
            1,
            0,
            "right preferred candidate",
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new(RIGHT, RIGHT_OK),
            FeatureKey::from("right-detour"),
            1,
            3,
            "right detour candidate",
        ))
}

fn infeasible_problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("infeasible-label-placement-repair")
        .with_item(CandidateSelectionItem::new(
            LEFT,
            vec![CandidateSelectionCandidate::new(LEFT_BAD)],
        ))
        .with_item(CandidateSelectionItem::new(
            RIGHT,
            vec![CandidateSelectionCandidate::new(RIGHT_BAD)],
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new(LEFT, LEFT_BAD),
            CandidateRef::new(RIGHT, RIGHT_BAD),
        ))
}

fn tie_break_problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("tie-break-label-placement-repair").with_item(
        CandidateSelectionItem::new(
            LEFT,
            vec![
                CandidateSelectionCandidate::new("candidate:b"),
                CandidateSelectionCandidate::new("candidate:a"),
            ],
        ),
    )
}

fn problem_with_frozen_item() -> CandidateSelectionProblem {
    feasible_problem().with_item(CandidateSelectionItem::new(
        FROZEN,
        vec![CandidateSelectionCandidate::new(FROZEN_STABLE)],
    ))
}
