// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS failure-explanation contract tests.

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use std::{cell::RefCell, rc::Rc};

use constraint_solver_core::{
    ConflictCore, CoreCompleteness, CoreConstraint, CoreMinimality, CpAssignment, EntityId,
    FailureExplanation, FailureExplanationSource, ForcedUnfreezeHint, LnsObservabilityOptions,
    LnsObservabilityRecords, LnsOptions, LnsProblem, LnsRepairStatus, Neighborhood,
    NeighborhoodExpansion, NeighborhoodFeedback, NeighborhoodSelector, RepairAssignment,
    RepairBackend, RepairBackendBatchAdapter, RepairCapabilities, RepairEvidence, RepairResult,
    RepairSubproblem, RunMetadata, RunTier, SourceLabel, UnfreezeHintStrength, ViolationKey,
    run_lns,
};

const BOX: &str = "box:label";
const ROUTE: &str = "route:connector";
const CONFLICT: &str = "constraint:placement-invalidates-route";
const SOURCE: &str = "source:domain-conflict";

#[derive(Clone, Debug, Eq, PartialEq)]
struct PlacementProblem {
    box_distance: i64,
    explain_failures: bool,
}

impl PlacementProblem {
    const fn new(box_distance: i64) -> Self {
        Self {
            box_distance,
            explain_failures: true,
        }
    }

    const fn without_domain_explanations(box_distance: i64) -> Self {
        Self {
            box_distance,
            explain_failures: false,
        }
    }
}

impl LnsProblem for PlacementProblem {
    type RepairUndo = i64;
    type StateSnapshot = constraint_solver_core::NoLnsStateSnapshot;

    fn fixture_name(&self) -> &str {
        "failure-explanation-placement"
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        normalized_score(self.box_distance.abs(), 0)
    }

    fn apply_repair_assignment(
        &mut self,
        context: constraint_solver_core::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
        let assignment = context.assignment;
        let undo = self.box_distance;
        let RepairAssignment::FiniteDomain(finite_assignment) = assignment else {
            return undo;
        };
        if let Some(value) = finite_assignment.get(BOX) {
            self.box_distance = value;
        }
        undo
    }

    fn undo_repair_assignment(&mut self, undo: Self::RepairUndo) {
        self.box_distance = undo;
    }

    fn explain_repair_failure(
        &self,
        _neighborhood: &Neighborhood,
        repair_status: &LnsRepairStatus,
        _backend_evidence: &[RepairEvidence],
    ) -> Option<FailureExplanation> {
        if !matches!(
            repair_status,
            LnsRepairStatus::Built {
                outcome: constraint_solver_core::LnsBuiltRepairStatus::Infeasible { .. },
                ..
            }
        ) {
            return None;
        }
        if !self.explain_failures {
            return None;
        }
        Some(domain_conflict_explanation())
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct PlacementBackend;

impl RepairBackend for PlacementBackend {
    fn backend_slot(&self) -> constraint_solver_model::BackendSlot {
        constraint_solver_model::BackendSlot::new(29)
    }
    fn backend_name(&self) -> &'static str {
        "placement-backend"
    }

    fn capabilities(&self) -> RepairCapabilities {
        RepairCapabilities {
            finite_domain_variables: true,
            hard_constraints: true,
            weighted_objective: true,
            evidence: true,
            deterministic_limits: true,
            ..RepairCapabilities::default()
        }
    }

    fn repair(&self, subproblem: &RepairSubproblem) -> RepairResult {
        if subproblem.name == "expanded-placement" {
            return repaired_box(subproblem, 0);
        }
        RepairResult::Infeasible {
            core: vec![ViolationKey::from(CONFLICT)],
        }
    }
}

#[derive(Debug)]
struct SingleNarrowSelector {
    emitted: bool,
    feedbacks: Rc<RefCell<Vec<NeighborhoodFeedback>>>,
}

impl SingleNarrowSelector {
    const fn new(feedbacks: Rc<RefCell<Vec<NeighborhoodFeedback>>>) -> Self {
        Self {
            emitted: false,
            feedbacks,
        }
    }
}

impl NeighborhoodSelector<PlacementProblem> for SingleNarrowSelector {
    fn selector_id(&self) -> &str {
        "single-narrow"
    }

    fn select(
        &mut self,
        _problem: &PlacementProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        if self.emitted {
            return None;
        }
        self.emitted = true;
        Some(narrow_neighborhood())
    }

    fn feedback(&mut self, feedback: &NeighborhoodFeedback) {
        self.feedbacks.borrow_mut().push(feedback.clone());
    }
}

#[derive(Debug)]
struct HintExpandingSelector {
    selected_count: usize,
    pending_hint: Option<ForcedUnfreezeHint>,
}

impl HintExpandingSelector {
    const fn new() -> Self {
        Self {
            selected_count: 0,
            pending_hint: None,
        }
    }
}

impl NeighborhoodSelector<PlacementProblem> for HintExpandingSelector {
    fn selector_id(&self) -> &str {
        "hint-expanding"
    }

    fn select(
        &mut self,
        _problem: &PlacementProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        if self.selected_count == 0 {
            self.selected_count = 1;
            return Some(narrow_neighborhood());
        }
        if self.selected_count > 1 {
            return None;
        }
        let hint = self.pending_hint.clone()?;
        self.selected_count = 2;
        let mut free_entities = vec![EntityId::from(BOX)];
        free_entities.extend(hint.entities.iter().cloned());
        Some(
            Neighborhood::new("expanded-placement", free_entities)
                .with_source_label(SourceLabel::from("source:expanded-from-explanation"))
                .with_expansion(NeighborhoodExpansion::from_hint(
                    &hint,
                    hint.entities.clone(),
                )),
        )
    }

    fn feedback(&mut self, feedback: &NeighborhoodFeedback) {
        if let Some(hint) = feedback.forced_unfreeze_hints().first() {
            self.pending_hint = Some(hint.clone());
        }
    }
}

#[test]
fn lns_records_domain_supplied_failure_explanation() {
    let feedbacks = Rc::new(RefCell::new(Vec::new()));
    let mut problem = PlacementProblem::new(2);
    let mut selector = SingleNarrowSelector::new(Rc::clone(&feedbacks));
    let backend = PlacementBackend;
    let expected = domain_conflict_explanation();

    let report = run_lns(
        &mut problem,
        &mut selector,
        &RepairBackendBatchAdapter::new(&backend),
        LnsOptions::synthetic(17, 1),
    )
    .expect("LNS run should succeed");

    assert_eq!(
        report.iterations.len(),
        1,
        "single narrow selector should emit one failed iteration"
    );
    assert_eq!(
        report.iterations[0].failure_explanation,
        Some(expected.clone()),
        "iteration report should preserve the domain explanation"
    );
    assert_eq!(
        feedbacks.borrow()[0].failure_explanation,
        Some(expected),
        "selector feedback should expose the same typed explanation"
    );
    assert!(
        feedbacks.borrow()[0].infeasible_core_is_explained(),
        "domain explanation should make the infeasible repair selector-actionable"
    );
    assert_eq!(
        feedbacks.borrow()[0].forced_unfreeze_hints()[0].strength,
        UnfreezeHintStrength::Required,
        "domain conflict should require expanding the coherent repair scope"
    );
}

#[test]
fn selector_can_expand_scope_from_forced_unfreeze_hint() {
    let mut problem = PlacementProblem::new(2);
    let mut selector = HintExpandingSelector::new();
    let backend = PlacementBackend;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &RepairBackendBatchAdapter::new(&backend),
        LnsOptions::synthetic(17, 2),
    )
    .expect("LNS run should succeed");

    assert_eq!(
        problem.box_distance, 0,
        "expanded repair should apply the improving box assignment"
    );
    assert_eq!(
        report.iterations.len(),
        2,
        "selector should fail once, expand once, then stop at the iteration budget"
    );
    assert_eq!(
        report.iterations[0].failure_explanation,
        Some(domain_conflict_explanation()),
        "first failed repair should preserve the explanation that drove expansion"
    );
    assert!(
        report.iterations[1]
            .neighborhood
            .free_entities
            .contains(&EntityId::from(ROUTE)),
        "expanded neighborhood should unfreeze the hinted route entity"
    );
    assert_eq!(
        report.iterations[1].neighborhood.expansions,
        vec![NeighborhoodExpansion::from_hint(
            &domain_conflict_explanation().forced_unfreeze_hints[0],
            vec![EntityId::from(ROUTE)],
        )],
        "expanded neighborhood should record why the route was added"
    );
    assert!(
        report.iterations[1].accepted,
        "expanded repair should be accepted after applying the hint"
    );

    let records = LnsObservabilityRecords::from_report(
        &report,
        LnsObservabilityOptions::new(RunMetadata::new(
            "failure-explanation",
            "expanded-scope",
            "hash:expanded-scope",
            17,
            RunTier::Dev,
        )),
    );
    assert_eq!(
        records.iterations[1].expansions, report.iterations[1].neighborhood.expansions,
        "observability rows should preserve typed neighborhood expansion evidence"
    );
}

#[test]
fn backend_infeasible_core_projects_to_typed_report_and_observability() {
    let feedbacks = Rc::new(RefCell::new(Vec::new()));
    let mut problem = PlacementProblem::without_domain_explanations(2);
    let mut selector = SingleNarrowSelector::new(Rc::clone(&feedbacks));
    let backend = PlacementBackend;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &RepairBackendBatchAdapter::new(&backend),
        LnsOptions::synthetic(17, 1),
    )
    .expect("LNS run should succeed");

    let Some(explanation) = report.iterations[0].failure_explanation.as_ref() else {
        panic!("backend infeasible core should project to a typed explanation");
    };
    assert_eq!(
        explanation.source,
        FailureExplanationSource::BackendUnsatCore,
        "fallback explanation should name the backend-unsat-core source"
    );
    assert_eq!(
        explanation.core.constraints,
        vec![CoreConstraint::new(CONFLICT)],
        "fallback explanation should expose public violation keys"
    );
    assert_eq!(
        explanation.core.completeness,
        CoreCompleteness::Partial,
        "fallback backend cores should not overclaim completeness"
    );
    assert_eq!(
        feedbacks.borrow()[0].failure_explanation.as_ref(),
        Some(explanation),
        "selector feedback should receive the typed backend-core explanation"
    );

    let records = LnsObservabilityRecords::from_report(
        &report,
        LnsObservabilityOptions::new(RunMetadata::new(
            "failure-explanation",
            "backend-core",
            "hash:backend-core",
            17,
            RunTier::Dev,
        )),
    );
    assert_eq!(
        records.iterations[0].failure_explanation.as_ref(),
        Some(explanation),
        "observability rows should project the typed backend-core explanation"
    );
}

#[test]
fn failure_explanation_canonicalizes_duplicate_unfreeze_hints() {
    let route_hint = ForcedUnfreezeHint::required(
        FailureExplanationSource::DomainConflict,
        vec![EntityId::from(ROUTE)],
    )
    .with_constraint(CONFLICT)
    .with_source_label(SOURCE);
    let box_hint = ForcedUnfreezeHint::suggested(
        FailureExplanationSource::CheckerFailure,
        vec![EntityId::from(BOX)],
    );

    let explanation = FailureExplanation::new(FailureExplanationSource::DomainConflict)
        .with_forced_unfreeze_hint(route_hint.clone())
        .with_forced_unfreeze_hint(box_hint.clone())
        .with_forced_unfreeze_hint(route_hint.clone());
    let mut expected = vec![route_hint, box_hint];
    expected.sort();

    assert_eq!(
        explanation.forced_unfreeze_hints().len(),
        2,
        "duplicate full unfreeze hints should be deduplicated"
    );
    assert_eq!(
        explanation.forced_unfreeze_hints(),
        expected.as_slice(),
        "unfreeze hints should use a deterministic full-value ordering"
    );
}

fn narrow_neighborhood() -> Neighborhood {
    Neighborhood::new("narrow-placement", vec![EntityId::from(BOX)])
        .with_reason("box move may invalidate a derived route")
}

fn repaired_box(subproblem: &RepairSubproblem, value: i64) -> RepairResult {
    let mut assignment = CpAssignment::default();
    for entity in &subproblem.free_entities {
        assignment.insert(entity.clone(), value);
    }
    RepairResult::Repaired {
        evidence: vec![RepairEvidence::backend_diagnostic(format!(
            "placement-backend:{}",
            subproblem.name
        ))],
        assignment: RepairAssignment::FiniteDomain(assignment),
        score_estimate: Some(normalized_score(0, 0).score),
    }
}

fn domain_conflict_explanation() -> FailureExplanation {
    FailureExplanation::new(FailureExplanationSource::DomainConflict)
        .with_core(
            ConflictCore::new(CoreCompleteness::Complete, CoreMinimality::NonMinimal)
                .with_entity(BOX)
                .with_constraint(CONFLICT)
                .with_source_label(SOURCE),
        )
        .with_forced_unfreeze_hint(
            ForcedUnfreezeHint::required(
                FailureExplanationSource::DomainConflict,
                vec![EntityId::from(ROUTE)],
            )
            .with_constraint(CONFLICT)
            .with_source_label(SOURCE),
        )
}
