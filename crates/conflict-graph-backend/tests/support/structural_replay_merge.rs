// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! KATs for first-divergence inventory merging.

#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::shadow_unrelated,
    reason = "canonical mismatch fixtures require explicit failure context"
)]

use std::num::NonZeroUsize;

use constraint_solver_model::{
    CandidateConflict, CandidateCost, CandidateCostSource, CandidateRef,
    CandidateSelectionCandidate, CandidateSelectionContradictionReplayError,
    CandidateSelectionItem, CandidateTupleCost, CpSolveBudget, EntityId, FeatureKey,
};

use super::{
    component_compatibility_inventory, graph_coloring_inventory, proof_with_inventory,
    request_support, witness_for,
};

fn mismatch(
    error: CandidateSelectionContradictionReplayError,
) -> constraint_solver_model::CandidateSelectionStructuralMismatch {
    let CandidateSelectionContradictionReplayError::InventoryMismatch { mismatch } = error else {
        panic!("expected an inventory mismatch");
    };
    *mismatch
}

#[test]
fn middle_inventory_divergences_retain_exact_direction_and_operands() {
    let graph = graph_coloring_inventory();
    let graph_witness = witness_for(&graph);
    let graph_request =
        request_support::request(&graph, CpSolveBudget::Unbounded, NonZeroUsize::MIN);

    let mut missing_conflict_inventory = graph_witness.inventory().clone();
    let missing_conflict = missing_conflict_inventory.conflicts.remove(1);
    let missing_conflict_error = mismatch(
        graph_request
            .replay_contradiction(&proof_with_inventory(
                &graph_witness,
                missing_conflict_inventory,
            ))
            .expect_err("middle conflict omission must be rejected"),
    );
    let constraint_solver_model::CandidateSelectionStructuralMismatch::MissingConflict { conflict } =
        missing_conflict_error
    else {
        panic!("expected middle missing conflict");
    };
    assert_eq!(*conflict, missing_conflict);

    let unexpected_conflict = CandidateConflict::new(
        CandidateRef::new("vertex:a", "blue"),
        CandidateRef::new("vertex:z", "blue"),
    );
    let unexpected_conflict_error = mismatch(
        graph_request
            .replay_contradiction(&proof_with_inventory(
                &graph_witness,
                graph_witness
                    .inventory()
                    .clone()
                    .with_conflict(unexpected_conflict.clone()),
            ))
            .expect_err("middle conflict insertion must be rejected"),
    );
    let constraint_solver_model::CandidateSelectionStructuralMismatch::UnexpectedConflict {
        conflict,
    } = unexpected_conflict_error
    else {
        panic!("expected middle unexpected conflict");
    };
    assert_eq!(*conflict, unexpected_conflict);

    let compatibility = component_compatibility_inventory();
    let compatibility_witness = witness_for(&compatibility);
    let compatibility_request =
        request_support::request(&compatibility, CpSolveBudget::Unbounded, NonZeroUsize::MIN);

    let mut missing_candidate_inventory = compatibility_witness.inventory().clone();
    let missing_candidate = missing_candidate_inventory
        .items
        .iter_mut()
        .find(|item| item.id == EntityId::from("component:renderer"))
        .expect("renderer item exists")
        .candidates
        .remove(1);
    let missing_candidate_error = mismatch(
        compatibility_request
            .replay_contradiction(&proof_with_inventory(
                &compatibility_witness,
                missing_candidate_inventory,
            ))
            .expect_err("middle candidate omission must be rejected"),
    );
    let constraint_solver_model::CandidateSelectionStructuralMismatch::MissingCandidate {
        item,
        candidate,
    } = missing_candidate_error
    else {
        panic!("expected middle missing candidate");
    };
    assert_eq!(item, EntityId::from("component:renderer"));
    assert_eq!(*candidate, missing_candidate);

    let unexpected_candidate = CandidateSelectionCandidate::new("version:1.5");
    let mut unexpected_candidate_inventory = compatibility_witness.inventory().clone();
    unexpected_candidate_inventory
        .items
        .iter_mut()
        .find(|item| item.id == EntityId::from("component:renderer"))
        .expect("renderer item exists")
        .candidates
        .push(unexpected_candidate.clone());
    let unexpected_candidate_error = mismatch(
        compatibility_request
            .replay_contradiction(&proof_with_inventory(
                &compatibility_witness,
                unexpected_candidate_inventory,
            ))
            .expect_err("middle candidate insertion must be rejected"),
    );
    let constraint_solver_model::CandidateSelectionStructuralMismatch::UnexpectedCandidate {
        item,
        candidate,
    } = unexpected_candidate_error
    else {
        panic!("expected middle unexpected candidate");
    };
    assert_eq!(item, EntityId::from("component:renderer"));
    assert_eq!(*candidate, unexpected_candidate);

    let mut missing_cost_inventory = compatibility_witness.inventory().clone();
    let missing_cost = missing_cost_inventory.costs.remove(1);
    let missing_cost_error = mismatch(
        compatibility_request
            .replay_contradiction(&proof_with_inventory(
                &compatibility_witness,
                missing_cost_inventory,
            ))
            .expect_err("middle scalar-cost omission must be rejected"),
    );
    let constraint_solver_model::CandidateSelectionStructuralMismatch::MissingCost { cost } =
        missing_cost_error
    else {
        panic!("expected middle missing scalar cost");
    };
    assert_eq!(*cost, missing_cost);

    let unexpected_cost = CandidateCost::new(
        CandidateRef::new("component:renderer", "version:1.5"),
        FeatureKey::new("compatibility-cost"),
        1,
        2,
        "between renderer versions",
    );
    let unexpected_cost_error = mismatch(
        compatibility_request
            .replay_contradiction(&proof_with_inventory(
                &compatibility_witness,
                compatibility_witness
                    .inventory()
                    .clone()
                    .with_cost(unexpected_cost.clone()),
            ))
            .expect_err("middle scalar-cost insertion must be rejected"),
    );
    let constraint_solver_model::CandidateSelectionStructuralMismatch::UnexpectedCost { cost } =
        unexpected_cost_error
    else {
        panic!("expected middle unexpected scalar cost");
    };
    assert_eq!(*cost, unexpected_cost);

    let duplicate_scalar_cost = CandidateCost::new(
        CandidateRef::new("component:renderer", "version:2"),
        FeatureKey::new("compatibility-cost"),
        1,
        20,
        "duplicate scalar cost",
    );
    let duplicate_scalar_problem = compatibility
        .clone()
        .with_cost(duplicate_scalar_cost.clone());
    let duplicate_scalar_request = request_support::request(
        &duplicate_scalar_problem,
        CpSolveBudget::Unbounded,
        NonZeroUsize::MIN,
    );
    let duplicate_scalar_witness = witness_for(&duplicate_scalar_problem);
    let mut missing_duplicate_scalar_inventory = duplicate_scalar_witness.inventory().clone();
    let duplicate_scalar_index = missing_duplicate_scalar_inventory
        .costs
        .iter()
        .position(|cost| cost == &duplicate_scalar_cost)
        .expect("duplicate scalar cost exists");
    assert_eq!(
        missing_duplicate_scalar_inventory
            .costs
            .remove(duplicate_scalar_index),
        duplicate_scalar_cost
    );
    let missing_duplicate_scalar_error = mismatch(
        duplicate_scalar_request
            .replay_contradiction(&proof_with_inventory(
                &duplicate_scalar_witness,
                missing_duplicate_scalar_inventory,
            ))
            .expect_err("duplicate scalar-cost omission must be rejected"),
    );
    let constraint_solver_model::CandidateSelectionStructuralMismatch::MissingCost { cost } =
        missing_duplicate_scalar_error
    else {
        panic!("expected missing duplicate scalar cost");
    };
    assert_eq!(*cost, duplicate_scalar_cost);

    let unexpected_duplicate_scalar_error = mismatch(
        compatibility_request
            .replay_contradiction(&proof_with_inventory(
                &compatibility_witness,
                compatibility_witness
                    .inventory()
                    .clone()
                    .with_cost(duplicate_scalar_cost.clone()),
            ))
            .expect_err("duplicate scalar-cost insertion must be rejected"),
    );
    let constraint_solver_model::CandidateSelectionStructuralMismatch::UnexpectedCost { cost } =
        unexpected_duplicate_scalar_error
    else {
        panic!("expected unexpected duplicate scalar cost");
    };
    assert_eq!(*cost, duplicate_scalar_cost);

    let mut large_duplicate_problem = component_compatibility_inventory();
    for value in 0_i64..4096 {
        large_duplicate_problem = large_duplicate_problem.with_cost(CandidateCost::new(
            CandidateRef::new("component:renderer", "version:2"),
            FeatureKey::new("large-duplicate-run"),
            1,
            value,
            format!("duplicate run entry {value}"),
        ));
    }
    let large_duplicate_request = request_support::request(
        &large_duplicate_problem,
        CpSolveBudget::Unbounded,
        NonZeroUsize::MIN,
    );
    let large_duplicate_witness = witness_for(&large_duplicate_problem);
    let mut missing_large_duplicate_inventory = large_duplicate_witness.inventory().clone();
    let large_duplicate_index = missing_large_duplicate_inventory
        .costs
        .iter()
        .position(|cost| {
            cost.feature == FeatureKey::new("large-duplicate-run") && cost.value == 2048
        })
        .expect("large duplicate cost exists");
    let missing_large_duplicate = missing_large_duplicate_inventory
        .costs
        .remove(large_duplicate_index);
    let missing_large_duplicate_error = mismatch(
        large_duplicate_request
            .replay_contradiction(&proof_with_inventory(
                &large_duplicate_witness,
                missing_large_duplicate_inventory,
            ))
            .expect_err("large duplicate-cost omission must be rejected"),
    );
    let constraint_solver_model::CandidateSelectionStructuralMismatch::MissingCost { cost } =
        missing_large_duplicate_error
    else {
        panic!("expected missing large duplicate scalar cost");
    };
    assert_eq!(*cost, missing_large_duplicate);

    let tuple_problem = compatibility
        .with_tuple_cost(tuple_cost("version:1", 1))
        .with_tuple_cost(tuple_cost("version:2", 2))
        .with_tuple_cost(tuple_cost("version:3", 3));
    let tuple_request =
        request_support::request(&tuple_problem, CpSolveBudget::Unbounded, NonZeroUsize::MIN);
    let tuple_witness = proof_with_inventory(&compatibility_witness, tuple_problem);

    let mut missing_tuple_inventory = tuple_witness.inventory().clone();
    let missing_tuple_cost = missing_tuple_inventory.tuple_costs.remove(1);
    let missing_tuple_error = mismatch(
        tuple_request
            .replay_contradiction(&proof_with_inventory(
                &tuple_witness,
                missing_tuple_inventory,
            ))
            .expect_err("middle tuple-cost omission must be rejected"),
    );
    let constraint_solver_model::CandidateSelectionStructuralMismatch::MissingTupleCost { cost } =
        missing_tuple_error
    else {
        panic!("expected middle missing tuple cost");
    };
    assert_eq!(*cost, missing_tuple_cost);

    let unexpected_tuple_cost = tuple_cost("version:1.5", 4);
    let mut expected_unexpected_tuple = unexpected_tuple_cost.clone();
    expected_unexpected_tuple.candidates.sort();
    expected_unexpected_tuple.sources.sort();
    let unexpected_tuple_error = mismatch(
        tuple_request
            .replay_contradiction(&proof_with_inventory(
                &tuple_witness,
                tuple_witness
                    .inventory()
                    .clone()
                    .with_tuple_cost(unexpected_tuple_cost),
            ))
            .expect_err("middle tuple-cost insertion must be rejected"),
    );
    let constraint_solver_model::CandidateSelectionStructuralMismatch::UnexpectedTupleCost { cost } =
        unexpected_tuple_error
    else {
        panic!("expected middle unexpected tuple cost");
    };
    assert_eq!(*cost, expected_unexpected_tuple);

    let duplicate_tuple_cost = tuple_cost("version:2", 20);
    let mut expected_duplicate_tuple = duplicate_tuple_cost.clone();
    expected_duplicate_tuple.candidates.sort();
    expected_duplicate_tuple.sources.sort();
    let unexpected_duplicate_tuple_error = mismatch(
        tuple_request
            .replay_contradiction(&proof_with_inventory(
                &tuple_witness,
                tuple_witness
                    .inventory()
                    .clone()
                    .with_tuple_cost(duplicate_tuple_cost),
            ))
            .expect_err("duplicate tuple-cost insertion must be rejected"),
    );
    let constraint_solver_model::CandidateSelectionStructuralMismatch::UnexpectedTupleCost { cost } =
        unexpected_duplicate_tuple_error
    else {
        panic!("expected unexpected duplicate tuple cost");
    };
    assert_eq!(*cost, expected_duplicate_tuple);

    let expanded_problem = graph.clone().with_item(CandidateSelectionItem::new(
        "vertex:c",
        vec![CandidateSelectionCandidate::new("red")],
    ));
    let expanded_witness = witness_for(&expanded_problem);
    let expanded_request = request_support::request(
        &expanded_problem,
        CpSolveBudget::Unbounded,
        NonZeroUsize::MIN,
    );
    let mut missing_item_inventory = expanded_witness.inventory().clone();
    let missing_item = missing_item_inventory.items.remove(1);
    let missing_item_error = mismatch(
        expanded_request
            .replay_contradiction(&proof_with_inventory(
                &expanded_witness,
                missing_item_inventory,
            ))
            .expect_err("middle item omission must be rejected"),
    );
    let constraint_solver_model::CandidateSelectionStructuralMismatch::MissingItem { item } =
        missing_item_error
    else {
        panic!("expected middle missing item");
    };
    assert_eq!(*item, missing_item);

    let unexpected_item =
        CandidateSelectionItem::new("vertex:ab", vec![CandidateSelectionCandidate::new("red")]);
    let unexpected_item_error = mismatch(
        graph_request
            .replay_contradiction(&proof_with_inventory(
                &graph_witness,
                graph.with_item(unexpected_item.clone()),
            ))
            .expect_err("middle item insertion must be rejected"),
    );
    let constraint_solver_model::CandidateSelectionStructuralMismatch::UnexpectedItem { item } =
        unexpected_item_error
    else {
        panic!("expected middle unexpected item");
    };
    assert_eq!(*item, unexpected_item);
}

fn tuple_cost(renderer_version: &str, value: i64) -> CandidateTupleCost {
    CandidateTupleCost::builder()
        .candidates([
            CandidateRef::new("component:renderer", renderer_version),
            CandidateRef::new("component:plugin", "version:4"),
        ])
        .feature("compatibility-interaction")
        .weight(1)
        .value(value)
        .description("version interaction")
        .sources([CandidateCostSource::new("middle-divergence-kat")])
        .build()
}
