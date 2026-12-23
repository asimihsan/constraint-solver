// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Executed portable proof for structural contradiction replay.

#![allow(
    clippy::expect_used,
    clippy::missing_assert_message,
    clippy::panic,
    clippy::print_stdout,
    reason = "this known-answer executable uses assertion context and a success marker as proof output"
)]

use std::num::NonZeroUsize;

use constraint_solver_conflict_graph_backend::ConflictGraphCandidateSelectionBackend;
use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionBackend as _, CandidateSelectionCandidate,
    CandidateSelectionItem, CandidateSelectionProblem, CandidateSelectionRetainedContradiction,
    CandidateSelectionSolveRequest, CandidateSelectionStatus, CpSolveBudget,
    ValidatedCandidateModel,
};

fn infeasible_problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("portable-structural-replay")
        .with_items([
            CandidateSelectionItem::new("left", vec![CandidateSelectionCandidate::new("red")]),
            CandidateSelectionItem::new("right", vec![CandidateSelectionCandidate::new("red")]),
            CandidateSelectionItem::new("uncited", vec![CandidateSelectionCandidate::new("only")]),
        ])
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("left", "red"),
            CandidateRef::new("right", "red"),
        ))
}

fn request(problem: &CandidateSelectionProblem) -> CandidateSelectionSolveRequest {
    CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(problem).expect("portable model validates"))
        .budget(CpSolveBudget::Unbounded)
        .pool(constraint_solver_model::CandidateSelectionPoolRequest::new(
            NonZeroUsize::MIN,
            constraint_solver_model::CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build()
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

fn main() {
    let problem = infeasible_problem();
    let report = ConflictGraphCandidateSelectionBackend
        .solve_request(request(&problem))
        .into_report();
    assert!(
        matches!(report.status(), CandidateSelectionStatus::Infeasible),
        "expected an infeasible proof"
    );

    let witness = report
        .evidence()
        .iter()
        .find_map(|evidence| {
            let retained = evidence.candidate_selection_retained_contradiction()?;
            match retained {
                CandidateSelectionRetainedContradiction::Replayable { chain: witness, .. } => {
                    Some(witness.as_ref())
                }
                CandidateSelectionRetainedContradiction::Absent(_) => None,
            }
        })
        .expect("infeasible proof retains a replayable contradiction");
    let encoded = serde_json::to_vec(witness).expect("contradiction encodes");
    let restored = serde_json::from_slice(&encoded).expect("contradiction decodes");
    assert_eq!(
        request(&problem).replay_contradiction(&restored),
        Ok(()),
        "portable contradiction must replay against the exact typed inventory"
    );

    for transition in restored.transitions() {
        match transition {
            constraint_solver_model::CandidateSelectionLogicalTransition::Decision {
                selected,
            } => assert_ne!(
                selected.item.as_str(),
                "uncited",
                "the negative-control item must not be cited by the contradiction"
            ),
            constraint_solver_model::CandidateSelectionLogicalTransition::ExactOneElimination {
                selected,
                removed,
            }
            | constraint_solver_model::CandidateSelectionLogicalTransition::PairConflictElimination {
                selected,
                removed,
            } => {
                assert_ne!(
                    selected.item.as_str(),
                    "uncited",
                    "the negative-control item must not be selected by the contradiction"
                );
                assert_ne!(
                    removed.item.as_str(),
                    "uncited",
                    "the negative-control item must not be removed by the contradiction"
                );
            }
            constraint_solver_model::CandidateSelectionLogicalTransition::NoSupportElimination {
                removed,
                support_item,
            } => {
                assert_ne!(removed.item.as_str(), "uncited");
                assert_ne!(support_item.as_str(), "uncited");
            }
        }
    }

    let mut incomplete_inventory = restored.inventory().clone();
    incomplete_inventory
        .items
        .retain(|item| item.id.as_str() != "uncited");
    let incomplete = proof_with_inventory(&restored, incomplete_inventory);
    let error = request(&problem)
        .replay_contradiction(&incomplete)
        .expect_err("dropping an uncited inventory item must weaken exact replay");
    let constraint_solver_model::CandidateSelectionContradictionReplayError::InventoryMismatch {
        mismatch,
    } = error
    else {
        panic!("expected an inventory mismatch for the incomplete proof");
    };
    let constraint_solver_model::CandidateSelectionStructuralMismatch::MissingItem { item } =
        *mismatch
    else {
        panic!("expected an exact missing-item mismatch");
    };
    assert_eq!(
        item.id.as_str(),
        "uncited",
        "the negative control must identify the dropped inventory item"
    );
    println!("portable structural replay: executed");
}
