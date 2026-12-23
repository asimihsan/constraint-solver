// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::expect_used,
    clippy::shadow_unrelated,
    clippy::too_many_lines,
    clippy::unreachable,
    reason = "canonical fixtures require explicit failure context"
)]

use std::num::NonZeroUsize;

use constraint_solver_conflict_graph_backend::ConflictGraphCandidateSelectionBackend;
use constraint_solver_model::{
    CandidateConflict, CandidateCost, CandidateCostSource, CandidateRef,
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionProblem,
    CandidateTupleCost, CpSolveBudget, FeatureKey,
};
use proptest::prelude::*;

use super::request_support;

#[path = "structural_replay_merge.rs"]
mod structural_replay_merge;

fn replayable_contradiction(
    report: &constraint_solver_model::CandidateSelectionReport,
) -> Option<&constraint_solver_model::CandidateSelectionContradiction> {
    report.evidence().iter().find_map(|evidence| {
        let retained = evidence.candidate_selection_retained_contradiction()?;
        if let constraint_solver_model::CandidateSelectionRetainedContradiction::Replayable {
            chain: witness,
            ..
        } = retained
        {
            Some(witness.as_ref())
        } else {
            None
        }
    })
}

fn graph_coloring_inventory() -> CandidateSelectionProblem {
    let colors = || {
        vec![
            CandidateSelectionCandidate::new("red"),
            CandidateSelectionCandidate::new("blue"),
        ]
    };
    CandidateSelectionProblem::new("canonical-graph-coloring")
        .with_items([
            CandidateSelectionItem::new("vertex:a", colors()),
            CandidateSelectionItem::new("vertex:b", colors()),
        ])
        .with_conflicts([
            CandidateConflict::new(
                CandidateRef::new("vertex:a", "red"),
                CandidateRef::new("vertex:b", "red"),
            ),
            CandidateConflict::new(
                CandidateRef::new("vertex:a", "red"),
                CandidateRef::new("vertex:b", "blue"),
            ),
            CandidateConflict::new(
                CandidateRef::new("vertex:a", "blue"),
                CandidateRef::new("vertex:b", "red"),
            ),
            CandidateConflict::new(
                CandidateRef::new("vertex:a", "blue"),
                CandidateRef::new("vertex:b", "blue"),
            ),
        ])
}

fn component_compatibility_inventory() -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new("canonical-component-compatibility")
        .with_items([
            CandidateSelectionItem::new(
                "component:renderer",
                vec![
                    CandidateSelectionCandidate::new("version:1"),
                    CandidateSelectionCandidate::new("version:2"),
                    CandidateSelectionCandidate::new("version:3"),
                ],
            ),
            CandidateSelectionItem::new(
                "component:plugin",
                vec![CandidateSelectionCandidate::new("version:4")],
            ),
        ])
        .with_cost(CandidateCost::new(
            CandidateRef::new("component:renderer", "version:1"),
            FeatureKey::new("compatibility-cost"),
            1,
            3,
            "older renderer",
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new("component:renderer", "version:2"),
            FeatureKey::new("compatibility-cost"),
            1,
            2,
            "middle renderer",
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new("component:renderer", "version:3"),
            FeatureKey::new("compatibility-cost"),
            1,
            1,
            "new renderer",
        ));
    for version in ["version:1", "version:2", "version:3"] {
        problem = problem.with_conflict(CandidateConflict::new(
            CandidateRef::new("component:renderer", version),
            CandidateRef::new("component:plugin", "version:4"),
        ));
    }
    problem
}

fn witness_for(
    problem: &CandidateSelectionProblem,
) -> constraint_solver_model::CandidateSelectionContradiction {
    let report = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        problem,
        CpSolveBudget::Unbounded,
    );
    replayable_contradiction(&report)
        .expect("canonical infeasible inventory retains a contradiction")
        .clone()
}

fn proof_with_inventory(
    witness: &constraint_solver_model::CandidateSelectionContradiction,
    inventory: CandidateSelectionProblem,
) -> constraint_solver_model::CandidateSelectionContradiction {
    let mut transitions = witness.transitions().cloned();
    let first_transition = transitions
        .next()
        .expect("contradiction has a first transition");
    constraint_solver_model::CandidateSelectionContradiction::builder()
        .inventory(inventory)
        .contradicted_item(witness.contradicted_item().clone())
        .first_transition(first_transition)
        .remaining_transitions(transitions.collect())
        .build()
}

#[test]
fn distinct_canonical_inventories_use_complete_typed_portable_proofs() {
    for problem in [
        graph_coloring_inventory(),
        component_compatibility_inventory(),
    ] {
        let witness = witness_for(&problem);
        assert_eq!(witness.validate_inventory(&problem), Ok(()));
        let encoded = serde_json::to_vec(&witness).expect("portable contradiction encoding");
        let restored: constraint_solver_model::CandidateSelectionContradiction =
            serde_json::from_slice(&encoded).expect("portable contradiction decoding");
        let mut permuted = problem;
        permuted.items.reverse();
        for item in &mut permuted.items {
            item.candidates.reverse();
        }
        permuted.conflicts.reverse();
        permuted.costs.reverse();
        let request =
            request_support::request(&permuted, CpSolveBudget::Unbounded, NonZeroUsize::MIN);
        assert_eq!(request.replay_contradiction(&restored), Ok(()));

        let mut renamed = permuted.clone();
        renamed.name = "different-readable-name".into();
        let renamed_request =
            request_support::request(&renamed, CpSolveBudget::Unbounded, NonZeroUsize::MIN);
        assert_eq!(renamed_request.replay_contradiction(&restored), Ok(()));
    }
}

#[test]
fn structural_replay_reports_the_first_actionable_inventory_fact() {
    let problem = graph_coloring_inventory();
    let witness = witness_for(&problem);
    let request = request_support::request(&problem, CpSolveBudget::Unbounded, NonZeroUsize::MIN);

    let mut missing_candidate = witness.inventory().clone();
    missing_candidate
        .items
        .iter_mut()
        .find(|item| item.id.as_str() == "vertex:a")
        .expect("graph-coloring item")
        .candidates
        .pop();
    let candidate_error = request
        .replay_contradiction(&proof_with_inventory(&witness, missing_candidate))
        .expect_err("missing candidate must be rejected");
    let constraint_solver_model::CandidateSelectionContradictionReplayError::InventoryMismatch {
        mismatch,
    } = candidate_error
    else {
        panic!("expected an inventory mismatch for a missing candidate");
    };
    let constraint_solver_model::CandidateSelectionStructuralMismatch::MissingCandidate {
        item,
        candidate,
    } = *mismatch
    else {
        panic!("expected an exact missing-candidate mismatch");
    };
    assert_eq!(item.as_str(), "vertex:a");
    assert_eq!(candidate.id.as_str(), "red");

    let mut changed_candidate = witness.inventory().clone();
    changed_candidate
        .items
        .iter_mut()
        .find(|item| item.id.as_str() == "vertex:a")
        .expect("graph-coloring item")
        .candidates[0]
        .id = "green".into();
    let changed_candidate_error = request
        .replay_contradiction(&proof_with_inventory(&witness, changed_candidate))
        .expect_err("changed candidate must be rejected");
    let constraint_solver_model::CandidateSelectionContradictionReplayError::InventoryMismatch {
        mismatch: changed_candidate_mismatch,
    } = changed_candidate_error
    else {
        panic!("expected changed-candidate inventory mismatch");
    };
    let constraint_solver_model::CandidateSelectionStructuralMismatch::MissingCandidate {
        item: changed_item,
        candidate: missing_changed_candidate,
    } = *changed_candidate_mismatch
    else {
        panic!("expected exact missing-candidate mismatch");
    };
    assert_eq!(changed_item.as_str(), "vertex:a");
    assert_eq!(missing_changed_candidate.id.as_str(), "blue");

    let mut missing_conflict = witness.inventory().clone();
    missing_conflict.conflicts.pop();
    let conflict_error = request
        .replay_contradiction(&proof_with_inventory(&witness, missing_conflict))
        .expect_err("missing conflict must be rejected");
    let constraint_solver_model::CandidateSelectionContradictionReplayError::InventoryMismatch {
        mismatch: conflict_mismatch,
    } = conflict_error
    else {
        panic!("expected an inventory mismatch for a missing conflict");
    };
    let constraint_solver_model::CandidateSelectionStructuralMismatch::MissingConflict { conflict } =
        *conflict_mismatch
    else {
        panic!("expected an exact missing-conflict mismatch");
    };
    assert_eq!(
        *conflict,
        CandidateConflict::new(
            CandidateRef::new("vertex:a", "red"),
            CandidateRef::new("vertex:b", "red"),
        )
    );

    let mut missing_item = witness.inventory().clone();
    missing_item.items.pop();
    let item_error = request
        .replay_contradiction(&proof_with_inventory(&witness, missing_item))
        .expect_err("missing item must be rejected");
    let constraint_solver_model::CandidateSelectionContradictionReplayError::InventoryMismatch {
        mismatch: item_mismatch,
    } = item_error
    else {
        panic!("expected an inventory mismatch for a missing item");
    };
    let constraint_solver_model::CandidateSelectionStructuralMismatch::MissingItem {
        item: missing_item_fact,
    } = *item_mismatch
    else {
        panic!("expected an exact missing-item mismatch");
    };
    assert_eq!(missing_item_fact.id.as_str(), "vertex:b");
    assert_eq!(
        missing_item_fact
            .candidates
            .iter()
            .map(|candidate_fact| candidate_fact.id.as_str())
            .collect::<Vec<_>>(),
        vec!["blue", "red"]
    );

    let extra_item =
        CandidateSelectionItem::new("vertex:z", vec![CandidateSelectionCandidate::new("green")]);
    let unexpected_item_error = request
        .replay_contradiction(&proof_with_inventory(
            &witness,
            witness.inventory().clone().with_item(extra_item.clone()),
        ))
        .expect_err("unexpected item must be rejected");
    let constraint_solver_model::CandidateSelectionContradictionReplayError::InventoryMismatch {
        mismatch: unexpected_item_mismatch,
    } = unexpected_item_error
    else {
        panic!("expected unexpected-item inventory mismatch");
    };
    let constraint_solver_model::CandidateSelectionStructuralMismatch::UnexpectedItem { item } =
        *unexpected_item_mismatch
    else {
        panic!("expected exact unexpected-item mismatch");
    };
    assert_eq!(*item, extra_item);

    let compatibility = component_compatibility_inventory();
    let compatibility_witness = witness_for(&compatibility);
    let compatibility_request =
        request_support::request(&compatibility, CpSolveBudget::Unbounded, NonZeroUsize::MIN);
    let mut changed_cost = compatibility_witness.inventory().clone();
    changed_cost.costs[0].value += 1;
    let cost_error = compatibility_request
        .replay_contradiction(&proof_with_inventory(&compatibility_witness, changed_cost))
        .expect_err("changed cost must be rejected");
    let constraint_solver_model::CandidateSelectionContradictionReplayError::InventoryMismatch {
        mismatch: cost_mismatch,
    } = cost_error
    else {
        panic!("expected an inventory mismatch for a changed cost");
    };
    let constraint_solver_model::CandidateSelectionStructuralMismatch::DifferentCost {
        expected,
        observed,
    } = *cost_mismatch
    else {
        panic!("expected an exact different-cost mismatch");
    };
    assert_eq!(expected.value, 3);
    assert_eq!(observed.value, 4);
    assert_eq!(expected.candidate, observed.candidate);
    assert_eq!(expected.feature, observed.feature);

    let tuple_cost = CandidateTupleCost::builder()
        .candidates([
            CandidateRef::new("component:renderer", "version:1"),
            CandidateRef::new("component:plugin", "version:4"),
        ])
        .feature("compatibility-interaction")
        .weight(1)
        .value(4)
        .description("older renderer plugin interaction")
        .sources([CandidateCostSource::new("canonical-component-fixture")])
        .build();
    let tuple_problem = compatibility.with_tuple_cost(tuple_cost);
    let tuple_request =
        request_support::request(&tuple_problem, CpSolveBudget::Unbounded, NonZeroUsize::MIN);
    let tuple_witness = proof_with_inventory(&compatibility_witness, tuple_problem);
    let mut changed_tuple_cost = tuple_witness.inventory().clone();
    changed_tuple_cost.tuple_costs[0].value += 1;
    let tuple_error = tuple_request
        .replay_contradiction(&proof_with_inventory(&tuple_witness, changed_tuple_cost))
        .expect_err("changed tuple cost must be rejected");
    let constraint_solver_model::CandidateSelectionContradictionReplayError::InventoryMismatch {
        mismatch: tuple_mismatch,
    } = tuple_error
    else {
        panic!("expected an inventory mismatch for a changed tuple cost");
    };
    let constraint_solver_model::CandidateSelectionStructuralMismatch::DifferentTupleCost {
        expected: expected_tuple,
        observed: observed_tuple,
    } = *tuple_mismatch
    else {
        panic!("expected an exact different-tuple-cost mismatch");
    };
    assert_eq!(expected_tuple.value, 4);
    assert_eq!(observed_tuple.value, 5);
    assert_eq!(expected_tuple.candidates, observed_tuple.candidates);
}

proptest! {
    #[test]
    fn generated_contradiction_proof_requires_every_inventory_fact(
        reverse in any::<bool>(),
        duplicate in any::<bool>(),
        extra_item in any::<bool>(),
        omitted_fact in 0_usize..3_usize,
    ) {
        let mut problem = graph_coloring_inventory();
        if extra_item {
            problem = problem.with_item(CandidateSelectionItem::new(
                "vertex:c",
                vec![CandidateSelectionCandidate::new("green")],
            ));
        }
        if reverse {
            problem.items.reverse();
            problem.conflicts.reverse();
        }
        if duplicate {
            problem = problem.with_conflict(CandidateConflict::new(
                CandidateRef::new("vertex:b", "blue"),
                CandidateRef::new("vertex:a", "red"),
            ));
        }
        let witness = witness_for(&problem);
        let request = request_support::request(&problem, CpSolveBudget::Unbounded, NonZeroUsize::MIN);
        prop_assert_eq!(request.replay_contradiction(&witness), Ok(()));
        let mut incomplete = witness.inventory().clone();
        match omitted_fact {
            0 => {
                incomplete.conflicts.pop();
            }
            1 => {
                let index = incomplete
                    .items
                    .iter()
                    .position(|item| item.id.as_str() == "vertex:c")
                    .unwrap_or_else(|| incomplete.items.len() - 1);
                incomplete.items.remove(index);
            }
            2 => {
                incomplete
                    .items
                    .iter_mut()
                    .find(|item| item.id.as_str() == "vertex:a")
                    .expect("graph-coloring item")
                    .candidates
                    .pop();
            }
            _ => unreachable!(),
        }
        let error = request
            .replay_contradiction(&proof_with_inventory(&witness, incomplete))
            .expect_err("dropping a required inventory fact must not preserve exact replay");
        let is_inventory_mismatch = matches!(
            error,
            constraint_solver_model::CandidateSelectionContradictionReplayError::InventoryMismatch { .. }
        );
        prop_assert!(is_inventory_mismatch);
    }
}
