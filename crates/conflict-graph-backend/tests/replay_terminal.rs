// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(missing_docs, reason = "integration test module has no public API")]
#![expect(
    clippy::expect_used,
    reason = "the terminal replay fixture is intentionally constructed as valid input"
)]

use std::num::NonZeroUsize;

use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionCandidate, CandidateSelectionContradiction,
    CandidateSelectionItem, CandidateSelectionLogicalTransition, CandidateSelectionProblem,
    CandidateSelectionSolveRequest, CpSolveBudget, ValidatedCandidateModel,
};

fn request(problem: &CandidateSelectionProblem) -> CandidateSelectionSolveRequest {
    CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(problem).expect("valid test model"))
        .budget(CpSolveBudget::Unbounded)
        .pool(constraint_solver_model::CandidateSelectionPoolRequest::new(
            NonZeroUsize::MIN,
            constraint_solver_model::CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build()
}

#[test]
fn root_self_conflict_rejects_a_nonempty_transition_chain() {
    let problem = CandidateSelectionProblem::new("root-self-conflict")
        .with_item(CandidateSelectionItem::new(
            "a",
            vec![CandidateSelectionCandidate::new("c0")],
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("a", "c0"),
        ));
    let contradiction = CandidateSelectionContradiction::builder()
        .inventory(problem.clone())
        .contradicted_item("a".into())
        .first_transition(CandidateSelectionLogicalTransition::Decision {
            selected: CandidateRef::new("a", "c0"),
        })
        .build();

    let error = request(&problem)
        .replay_contradiction(&contradiction)
        .expect_err("a root wipeout cannot accept a fabricated transition");
    assert!(matches!(
        error,
        constraint_solver_model::CandidateSelectionContradictionReplayError::
            UnexpectedTransitionAfterWipeout { item }
            if item == "a".into()
    ));
}

#[test]
fn corrupted_no_support_evidence_is_rejected_by_structural_replay() {
    let problem = CandidateSelectionProblem::new("corrupted-no-support")
        .with_item(CandidateSelectionItem::new(
            "a",
            vec![
                CandidateSelectionCandidate::new("c0"),
                CandidateSelectionCandidate::new("c1"),
            ],
        ))
        .with_item(CandidateSelectionItem::new(
            "b",
            vec![
                CandidateSelectionCandidate::new("c0"),
                CandidateSelectionCandidate::new("c1"),
            ],
        ))
        .with_conflicts([
            CandidateConflict::new(CandidateRef::new("a", "c0"), CandidateRef::new("b", "c0")),
            CandidateConflict::new(CandidateRef::new("a", "c0"), CandidateRef::new("b", "c1")),
            CandidateConflict::new(CandidateRef::new("a", "c1"), CandidateRef::new("b", "c0")),
            CandidateConflict::new(CandidateRef::new("a", "c1"), CandidateRef::new("b", "c1")),
        ]);
    let contradiction = CandidateSelectionContradiction::builder()
        .inventory(problem.clone())
        .contradicted_item("a".into())
        .first_transition(CandidateSelectionLogicalTransition::NoSupportElimination {
            removed: CandidateRef::new("a", "c0"),
            support_item: "b".into(),
        })
        .remaining_transitions(vec![
            CandidateSelectionLogicalTransition::NoSupportElimination {
                removed: CandidateRef::new("a", "c1"),
                support_item: "a".into(),
            },
        ])
        .build();

    let error = request(&problem)
        .replay_contradiction(&contradiction)
        .expect_err("a changed support item must not be accepted");
    assert!(matches!(
        error,
        constraint_solver_model::CandidateSelectionContradictionReplayError::NoSupportAntecedent { .. }
    ));
}
