// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Compound metadata scoping regression tests.

#![allow(
    clippy::missing_assert_message,
    clippy::panic,
    reason = "Contract tests keep setup compact and assert acceptance criteria directly."
)]

use constraint_solver_core::{
    CandidateConflict, CandidateRef, CandidateSelectionAssignment,
    CandidateSelectionRepairAssembly, CompoundRepairCandidate, CompoundRepairDecisionGroup,
    CompoundRepairSelection, CompoundRepairSelectionBuilder, EntityId, NeighborhoodScope,
    RegionKey, RepairEvidence, RepairMode, RepairModel,
};

#[path = "support/normalized_score.rs"]
mod normalized_score_support;
use normalized_score_support::normalized_score;

const ENTITY_A: &str = "domain:component-a";
const ENTITY_B: &str = "domain:component-b";
const ENTITY_C: &str = "domain:component-c";
const DECISION_A: &str = "decision:local-a";
const DECISION_B: &str = "decision:local-b";
const DECISION_C: &str = "decision:local-c";
const A_KEEP: &str = "candidate:a-keep";
const A_MOVE: &str = "candidate:a-move";
const B_KEEP: &str = "candidate:b-keep";
const B_REPAIR: &str = "candidate:b-repair";
const C_KEEP: &str = "candidate:c-keep";
const C_SWAP: &str = "candidate:c-swap";

#[test]
fn out_of_scope_compound_metadata_is_filtered_after_full_model_validation() {
    let subproblem = assemble_with_scope(
        compound_selection(),
        vec![EntityId::from(DECISION_A), EntityId::from(DECISION_B)],
        Vec::new(),
        CandidateSelectionAssignment::default(),
        NeighborhoodScope::new(
            "compound-local-neighborhood",
            vec![EntityId::from(ENTITY_A), EntityId::from(ENTITY_B)],
        ),
    )
    .validate()
    .expect("full-model metadata for out-of-scope decisions should validate")
    .assemble_subproblem(normalized_score(0, 0));

    assert_scoped_items(&subproblem, &[DECISION_A, DECISION_B]);
    assert!(
        subproblem.evidence.contains(
            &RepairEvidence::CandidateSelectionCompoundCandidateMetadataCount { count: 4 }
        )
    );
    assert!(!subproblem.evidence.contains(
        &RepairEvidence::CandidateSelectionCompoundCandidateChangedEntities {
            candidate: reference(DECISION_C, C_SWAP),
            changed_entities: vec![EntityId::from(ENTITY_C)],
        }
    ));
}

#[test]
fn frozen_pruned_compound_metadata_is_filtered_after_full_model_validation() {
    let mut reference_assignment = CandidateSelectionAssignment::default();
    reference_assignment.insert(EntityId::from(DECISION_B), EntityId::from(B_KEEP));

    let assembly = assemble_with_scope(
        compound_selection(),
        vec![EntityId::from(DECISION_A), EntityId::from(DECISION_C)],
        vec![EntityId::from(DECISION_B)],
        reference_assignment,
        NeighborhoodScope::new(
            "compound-local-neighborhood",
            vec![EntityId::from(ENTITY_A), EntityId::from(ENTITY_C)],
        )
        .with_frozen_entities(vec![EntityId::from(ENTITY_B)]),
    )
    .validate()
    .expect("metadata for frozen-pruned candidates should validate")
    .assemble(normalized_score(0, 0));
    let subproblem = &assembly.subproblem;

    assert_scoped_items(subproblem, &[DECISION_A, DECISION_C]);
    assert!(
        subproblem.evidence.contains(
            &RepairEvidence::CandidateSelectionCompoundCandidateMetadataCount { count: 3 }
        )
    );
    assert!(!subproblem.evidence.contains(
        &RepairEvidence::CandidateSelectionCompoundCandidateChangedEntities {
            candidate: reference(DECISION_A, A_MOVE),
            changed_entities: vec![EntityId::from(ENTITY_A), EntityId::from(ENTITY_B)],
        }
    ));
    assert!(assembly.report.evidence.contains(
        &RepairEvidence::CandidateSelectionFrozenConflictPruned {
            pruned: reference(DECISION_A, A_MOVE),
            frozen: reference(DECISION_B, B_KEEP),
        }
    ));
}

fn assemble_with_scope(
    selection: CompoundRepairSelection,
    decision_items: Vec<EntityId>,
    frozen_decision_items: Vec<EntityId>,
    reference_assignment: CandidateSelectionAssignment,
    scope: NeighborhoodScope,
) -> CandidateSelectionRepairAssembly {
    CandidateSelectionRepairAssembly::builder()
        .problem(selection.problem)
        .reference_assignment(reference_assignment)
        .scope(
            scope
                .with_dirty_regions(vec![RegionKey::from("region:local")])
                .with_source_label("source:compound-options"),
        )
        .decision_items(decision_items)
        .frozen_decision_items(frozen_decision_items)
        .compound_candidates(selection.candidates)
        .mode(RepairMode::BoundedImprovement)
        .build()
}

fn compound_selection() -> CompoundRepairSelection {
    CompoundRepairSelectionBuilder::new("compound-local-repair")
        .with_group(
            CompoundRepairDecisionGroup::new(DECISION_A)
                .with_candidate_metadata(CompoundRepairCandidate::new(
                    reference(DECISION_A, A_KEEP),
                    Vec::new(),
                ))
                .with_candidate_metadata(CompoundRepairCandidate::new(
                    reference(DECISION_A, A_MOVE),
                    vec![EntityId::from(ENTITY_A), EntityId::from(ENTITY_B)],
                )),
        )
        .with_group(
            CompoundRepairDecisionGroup::new(DECISION_B)
                .with_candidate_metadata(CompoundRepairCandidate::new(
                    reference(DECISION_B, B_KEEP),
                    Vec::new(),
                ))
                .with_candidate_metadata(CompoundRepairCandidate::new(
                    reference(DECISION_B, B_REPAIR),
                    vec![EntityId::from(ENTITY_B)],
                )),
        )
        .with_group(
            CompoundRepairDecisionGroup::new(DECISION_C)
                .with_candidate_metadata(CompoundRepairCandidate::new(
                    reference(DECISION_C, C_KEEP),
                    Vec::new(),
                ))
                .with_candidate_metadata(CompoundRepairCandidate::new(
                    reference(DECISION_C, C_SWAP),
                    vec![EntityId::from(ENTITY_C)],
                )),
        )
        .with_conflict(CandidateConflict::new(
            reference(DECISION_A, A_MOVE),
            reference(DECISION_B, B_KEEP),
        ))
        .build()
}

fn assert_scoped_items(subproblem: &constraint_solver_core::RepairSubproblem, expected: &[&str]) {
    let Some(RepairModel::CandidateSelection(problem)) = &subproblem.model else {
        panic!("expected candidate-selection repair model");
    };
    assert_eq!(
        problem
            .items
            .iter()
            .map(|item| item.id.clone())
            .collect::<Vec<_>>(),
        expected
            .iter()
            .copied()
            .map(EntityId::from)
            .collect::<Vec<_>>()
    );
}

fn reference(item: &'static str, candidate: &'static str) -> CandidateRef {
    CandidateRef::new(item, candidate)
}
