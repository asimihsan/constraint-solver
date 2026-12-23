// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Compound candidate-selection repair contract tests.

#![allow(
    clippy::missing_assert_message,
    clippy::panic,
    reason = "Contract tests keep setup compact and assert acceptance criteria directly."
)]

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use constraint_solver_core::{
    CandidateConflict, CandidateCost, CandidateRef, CandidateSelectionAssignment,
    CandidateSelectionRepairAssembly, CandidateSelectionRepairAssemblyError,
    CandidateSelectionRepairBackend, CandidateSelectionRepairValidationFailure,
    CompoundRepairCandidate, CompoundRepairDecisionGroup, CompoundRepairSelection,
    CompoundRepairSelectionBuilder, EntityId, FeatureKey, LnsOptions, LnsProblem,
    LnsRepairBuildFailure, Neighborhood, NeighborhoodScope, NeighborhoodSelector, RegionKey,
    RepairAssignment, RepairBackend as _, RepairEvidence, RepairMode, RepairModel,
    RepairSubproblem, SmallCandidateSelectionBackend, SourceLabel, run_lns,
};

const ENTITY_A: &str = "domain:component-a";
const ENTITY_B: &str = "domain:component-b";
const ENTITY_C: &str = "domain:component-c";
const ENTITY_OUTSIDE: &str = "domain:outside";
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
fn compound_repair_separates_decision_items_from_changed_domain_entities() {
    let selection = compound_selection();
    let assembly = assemble_compound(selection)
        .validate()
        .expect("compound repair assembly should validate")
        .assemble(normalized_score(1, 10));

    assert_eq!(assembly.subproblem.free_entities, domain_free_entities(),);
    assert_eq!(assembly.subproblem.decision_entities, decision_items(),);
    assert_eq!(
        assembly.subproblem.assignment_scope_entities(),
        decision_items().as_slice(),
    );
    assert_scoped_decision_model(&assembly.subproblem);
    assert_compound_evidence(&assembly.subproblem.evidence);

    let backend = CandidateSelectionRepairBackend::new(SmallCandidateSelectionBackend);
    let repair = backend.repair(&assembly.subproblem);
    let constraint_solver_core::RepairResult::Repaired { assignment, .. } = repair else {
        panic!("compound candidate repair should solve");
    };
    let RepairAssignment::CandidateSelection(choices) = assignment else {
        panic!("compound repair should return candidate-selection assignment");
    };
    assert_eq!(choices.get(DECISION_A), Some(&EntityId::from(A_MOVE)));
    assert_eq!(choices.get(DECISION_B), Some(&EntityId::from(B_REPAIR)));
    assert_eq!(choices.get(ENTITY_A), None);
}

#[test]
fn compound_repair_lns_report_preserves_provenance() {
    let backend = CandidateSelectionRepairBackend::new(SmallCandidateSelectionBackend);
    let mut domain = CompoundDomain::new();
    let mut selector = OneCompoundNeighborhood::new();

    let report = run_lns(
        &mut domain,
        &mut selector,
        &backend,
        LnsOptions::synthetic(7, 1),
    )
    .expect("LNS run should succeed");

    assert_eq!(report.accepted_count, 1);
    assert_eq!(report.returned_score.score.values()[0], 0);
    assert_eq!(report.iterations.len(), 1);
    assert!(report.iterations[0].accepted);
    assert!(
        report.iterations[0]
            .backend_evidence
            .contains(&changed_entities_evidence())
    );
    assert_eq!(
        domain.selected.get(DECISION_A),
        Some(&EntityId::from(A_MOVE))
    );
}

#[test]
fn compound_repair_domain_validator_rejects_bad_provenance() {
    let validator =
        |context: constraint_solver_core::CandidateSelectionRepairValidationContext<'_>| {
            let invalid = context.compound_candidates().iter().find(|candidate| {
                candidate
                    .source_labels
                    .contains(&SourceLabel::from("source:old-state"))
                    && candidate
                        .source_labels
                        .contains(&SourceLabel::from("source:new-state"))
            });
            let Some(candidate) = invalid else {
                return Ok(());
            };
            Err(
                CandidateSelectionRepairValidationFailure::new("validator:compound-provenance")
                    .with_candidate_refs(vec![candidate.candidate.clone()])
                    .with_entities(candidate.changed_entities.clone())
                    .with_severity(9),
            )
        };

    let mut selection = compound_selection();
    let candidate = selection
        .candidates
        .iter_mut()
        .find(|candidate| candidate.candidate == reference(DECISION_A, A_MOVE))
        .expect("a-move metadata exists");
    candidate
        .source_labels
        .push(SourceLabel::from("source:old-state"));
    candidate
        .source_labels
        .push(SourceLabel::from("source:new-state"));

    assert_eq!(
        assemble_compound(selection)
            .validate_with_validators(&[&validator])
            .expect_err("validator should reject incompatible provenance"),
        CandidateSelectionRepairAssemblyError::DomainValidation {
            failure: CandidateSelectionRepairValidationFailure::new(
                "validator:compound-provenance",
            )
            .with_candidate_refs(vec![reference(DECISION_A, A_MOVE)])
            .with_entities(vec![EntityId::from(ENTITY_A), EntityId::from(ENTITY_B)])
            .with_severity(9),
        }
    );
}

#[test]
fn invalid_compound_metadata_fails_closed() {
    let selection = compound_selection();
    let mut missing_metadata = selection.clone();
    missing_metadata.candidates.pop();
    assert_eq!(
        assemble_compound(missing_metadata)
            .validate()
            .expect_err("explicit decision scope requires candidate metadata"),
        CandidateSelectionRepairAssemblyError::MissingCompoundCandidateMetadata {
            candidate: reference(DECISION_C, C_SWAP),
        }
    );

    let mut outside_entity = selection.clone();
    outside_entity
        .candidates
        .iter_mut()
        .find(|candidate| candidate.candidate == reference(DECISION_A, A_MOVE))
        .expect("a-move metadata exists")
        .changed_entities
        .push(EntityId::from(ENTITY_OUTSIDE));
    assert_eq!(
        assemble_compound(outside_entity)
            .validate()
            .expect_err("changed entities must stay inside free domain scope"),
        CandidateSelectionRepairAssemblyError::CompoundChangedEntityOutsideScope {
            candidate: reference(DECISION_A, A_MOVE),
            entity: EntityId::from(ENTITY_OUTSIDE),
        }
    );

    let mut unknown_candidate = selection;
    unknown_candidate
        .candidates
        .push(CompoundRepairCandidate::new(
            reference("decision:missing", "candidate:missing"),
            vec![EntityId::from(ENTITY_A)],
        ));
    assert_eq!(
        assemble_compound(unknown_candidate)
            .validate()
            .expect_err("metadata must reference scoped candidates"),
        CandidateSelectionRepairAssemblyError::UnknownCompoundCandidate {
            candidate: reference("decision:missing", "candidate:missing"),
        }
    );
}

fn assemble_compound(selection: CompoundRepairSelection) -> CandidateSelectionRepairAssembly {
    let decision_items = selection.decision_items();
    CandidateSelectionRepairAssembly::builder()
        .problem(selection.problem)
        .reference_assignment(CandidateSelectionAssignment::default())
        .scope(compound_scope())
        .decision_items(decision_items)
        .frozen_decision_items(Vec::new())
        .compound_candidates(selection.candidates)
        .mode(RepairMode::BoundedImprovement)
        .evidence(vec![RepairEvidence::domain_label(
            "fixture:compound-repair",
        )])
        .build()
}

fn compound_selection() -> CompoundRepairSelection {
    CompoundRepairSelectionBuilder::new("compound-local-repair")
        .with_group(
            CompoundRepairDecisionGroup::new(DECISION_A)
                .with_candidate_metadata(
                    CompoundRepairCandidate::new(reference(DECISION_A, A_KEEP), vec![])
                        .with_source_label("source:stable"),
                )
                .with_candidate_metadata(
                    CompoundRepairCandidate::new(
                        reference(DECISION_A, A_MOVE),
                        vec![EntityId::from(ENTITY_A), EntityId::from(ENTITY_B)],
                    )
                    .with_source_label("source:hypothesis-a")
                    .with_dirty_region("region:local"),
                ),
        )
        .with_group(
            CompoundRepairDecisionGroup::new(DECISION_B)
                .with_candidate_metadata(
                    CompoundRepairCandidate::new(reference(DECISION_B, B_KEEP), vec![])
                        .with_source_label("source:stable"),
                )
                .with_candidate_metadata(
                    CompoundRepairCandidate::new(
                        reference(DECISION_B, B_REPAIR),
                        vec![EntityId::from(ENTITY_B)],
                    )
                    .with_source_label("source:hypothesis-a")
                    .with_dirty_region("region:local"),
                ),
        )
        .with_group(
            CompoundRepairDecisionGroup::new(DECISION_C)
                .with_candidate_metadata(
                    CompoundRepairCandidate::new(reference(DECISION_C, C_KEEP), vec![])
                        .with_source_label("source:stable"),
                )
                .with_candidate_metadata(
                    CompoundRepairCandidate::new(
                        reference(DECISION_C, C_SWAP),
                        vec![EntityId::from(ENTITY_C)],
                    )
                    .with_source_label("source:hypothesis-b")
                    .with_dirty_region("region:local"),
                ),
        )
        .with_conflict(CandidateConflict::new(
            reference(DECISION_A, A_MOVE),
            reference(DECISION_B, B_KEEP),
        ))
        .with_conflict(CandidateConflict::new(
            reference(DECISION_B, B_REPAIR),
            reference(DECISION_C, C_KEEP),
        ))
        .with_cost(cost(DECISION_A, A_KEEP, 4))
        .with_cost(cost(DECISION_A, A_MOVE, 0))
        .with_cost(cost(DECISION_B, B_KEEP, 0))
        .with_cost(cost(DECISION_B, B_REPAIR, 2))
        .with_cost(cost(DECISION_C, C_KEEP, 3))
        .with_cost(cost(DECISION_C, C_SWAP, 0))
        .build()
}

fn assert_scoped_decision_model(subproblem: &RepairSubproblem) {
    let Some(RepairModel::CandidateSelection(problem)) = &subproblem.model else {
        panic!("expected candidate-selection repair model");
    };
    assert_eq!(
        problem
            .items
            .iter()
            .map(|item| item.id.clone())
            .collect::<Vec<_>>(),
        decision_items(),
    );
}

fn assert_compound_evidence(evidence: &[RepairEvidence]) {
    assert!(
        evidence.contains(
            &RepairEvidence::CandidateSelectionCompoundCandidateMetadataCount { count: 6 }
        )
    );
    assert!(evidence.contains(&changed_entities_evidence()));
}

fn changed_entities_evidence() -> RepairEvidence {
    RepairEvidence::CandidateSelectionCompoundCandidateChangedEntities {
        candidate: reference(DECISION_A, A_MOVE),
        changed_entities: vec![EntityId::from(ENTITY_A), EntityId::from(ENTITY_B)],
    }
}

#[derive(Clone, Debug)]
struct CompoundDomain {
    selected: CandidateSelectionAssignment,
    score: constraint_solver_core::EvaluatedScore,
}

impl CompoundDomain {
    fn new() -> Self {
        Self {
            selected: CandidateSelectionAssignment::default(),
            score: normalized_score(1, 10),
        }
    }
}

impl LnsProblem for CompoundDomain {
    type RepairUndo = (
        CandidateSelectionAssignment,
        constraint_solver_core::EvaluatedScore,
    );
    type StateSnapshot = constraint_solver_core::NoLnsStateSnapshot;

    fn fixture_name(&self) -> &str {
        "compound-candidate-repair"
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        self.score.clone()
    }

    fn build_repair_subproblem(
        &self,
        _neighborhood: &Neighborhood,
    ) -> Result<RepairSubproblem, LnsRepairBuildFailure> {
        assemble_compound(compound_selection())
            .validate()
            .map(|validated| validated.assemble_subproblem(self.score.clone()))
            .map_err(CandidateSelectionRepairAssemblyError::into_lns_build_failure)
    }

    fn apply_repair_assignment(
        &mut self,
        context: constraint_solver_core::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
        let assignment = context.assignment;
        let undo = (self.selected.clone(), self.score.clone());
        let RepairAssignment::CandidateSelection(selected) = assignment else {
            panic!("compound domain expects candidate-selection repair");
        };
        self.selected = selected.clone();
        self.score = normalized_score(0, 0);
        undo
    }

    fn undo_repair_assignment(&mut self, undo: Self::RepairUndo) {
        (self.selected, self.score) = undo;
    }
}

#[derive(Clone, Debug)]
struct OneCompoundNeighborhood {
    used: bool,
}

impl OneCompoundNeighborhood {
    const fn new() -> Self {
        Self { used: false }
    }
}

impl NeighborhoodSelector<CompoundDomain> for OneCompoundNeighborhood {
    fn selector_id(&self) -> &str {
        "selector:compound-repair"
    }

    fn select(
        &mut self,
        _problem: &CompoundDomain,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        if self.used {
            None
        } else {
            self.used = true;
            Some(compound_scope())
        }
    }
}

fn compound_scope() -> NeighborhoodScope {
    NeighborhoodScope::new("compound-local-neighborhood", domain_free_entities())
        .with_frozen_entities(vec![EntityId::from("domain:context")])
        .with_dirty_regions(vec![RegionKey::from("region:local")])
        .with_source_label("source:compound-options")
        .with_reason("coherent synthetic compound repair")
}

fn domain_free_entities() -> Vec<EntityId> {
    [ENTITY_A, ENTITY_B, ENTITY_C]
        .into_iter()
        .map(EntityId::from)
        .collect()
}

fn decision_items() -> Vec<EntityId> {
    [DECISION_A, DECISION_B, DECISION_C]
        .into_iter()
        .map(EntityId::from)
        .collect()
}

fn cost(item: &'static str, candidate: &'static str, value: i64) -> CandidateCost {
    CandidateCost::new(
        reference(item, candidate),
        FeatureKey::from("feature:compound-cost"),
        1,
        value,
        format!("compound repair cost for {item}/{candidate}"),
    )
}

fn reference(item: &'static str, candidate: &'static str) -> CandidateRef {
    CandidateRef::new(item, candidate)
}
