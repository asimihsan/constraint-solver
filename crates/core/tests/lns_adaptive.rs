// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Adaptive LNS neighborhood selection contract tests.

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use std::{cell::RefCell, rc::Rc};

use constraint_solver_core::{
    CompoundNeighborhoodSelector, CpAssignment, EntityId, LnsOptions, LnsProblem, Neighborhood,
    NeighborhoodFeedback, NeighborhoodOutcomeKind, NeighborhoodSelector, RepairAssignment,
    RepairBackend, RepairBatch, RepairBatchBackend, RepairCapabilities, RepairEvidence,
    RepairResult, RepairSubproblem, SelectorId, SelectorSlot, StopReason, ViolationKey, run_lns,
};

const FOCUS: &str = "entity:focus";

#[derive(Clone, Debug, Eq, PartialEq)]
struct ToyProblem {
    focus: i64,
}

impl ToyProblem {
    const fn new(focus: i64) -> Self {
        Self { focus }
    }
}

impl LnsProblem for ToyProblem {
    type RepairUndo = i64;
    type StateSnapshot = constraint_solver_core::NoLnsStateSnapshot;

    fn fixture_name(&self) -> &str {
        "adaptive-toy"
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        normalized_score(self.focus.abs(), 0)
    }

    fn apply_repair_assignment(
        &mut self,
        context: constraint_solver_core::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
        let assignment = context.assignment;
        let undo = self.focus;
        let RepairAssignment::FiniteDomain(repair_assignment) = assignment else {
            return undo;
        };
        if let Some(value) = repair_assignment.get(FOCUS) {
            self.focus = value;
        }
        undo
    }

    fn undo_repair_assignment(&mut self, undo: Self::RepairUndo) {
        self.focus = undo;
    }
}

#[derive(Debug, Default)]
struct RecordingSelector {
    name: &'static str,
    feedbacks: Rc<RefCell<Vec<NeighborhoodFeedback>>>,
}

impl RecordingSelector {
    const fn new(name: &'static str, feedbacks: Rc<RefCell<Vec<NeighborhoodFeedback>>>) -> Self {
        Self { name, feedbacks }
    }
}

impl NeighborhoodSelector<ToyProblem> for RecordingSelector {
    fn selector_id(&self) -> &str {
        self.name
    }

    fn select(
        &mut self,
        _problem: &ToyProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        Some(
            Neighborhood::new(self.name, vec![EntityId::from(FOCUS)])
                .with_reason(format!("selector:{}", self.name)),
        )
    }

    fn feedback(&mut self, feedback: &NeighborhoodFeedback) {
        self.feedbacks.borrow_mut().push(feedback.clone());
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct EmptySelector;

impl NeighborhoodSelector<ToyProblem> for EmptySelector {
    fn selector_id(&self) -> &str {
        "empty"
    }

    fn select(
        &mut self,
        _problem: &ToyProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        None
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct GrowingSelector {
    feedbacks: Rc<RefCell<Vec<NeighborhoodOutcomeKind>>>,
    use_wide_scope: bool,
}

impl GrowingSelector {
    const fn new(feedbacks: Rc<RefCell<Vec<NeighborhoodOutcomeKind>>>) -> Self {
        Self {
            feedbacks,
            use_wide_scope: false,
        }
    }
}

impl NeighborhoodSelector<ToyProblem> for GrowingSelector {
    fn selector_id(&self) -> &str {
        "growing"
    }

    fn select(
        &mut self,
        _problem: &ToyProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        let name = if self.use_wide_scope { "wide" } else { "small" };
        Some(
            Neighborhood::new(name, vec![EntityId::from(FOCUS)])
                .with_reason("feedback-controlled scope"),
        )
    }

    fn feedback(&mut self, feedback: &NeighborhoodFeedback) {
        self.feedbacks.borrow_mut().push(feedback.outcome.clone());
        if matches!(
            feedback.outcome,
            NeighborhoodOutcomeKind::Rejected
                | NeighborhoodOutcomeKind::AcceptedNonImprovement
                | NeighborhoodOutcomeKind::Infeasible
        ) {
            self.use_wide_scope = true;
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct BackendByNeighborhood;

impl RepairBackend for BackendByNeighborhood {
    fn backend_slot(&self) -> constraint_solver_model::BackendSlot {
        constraint_solver_model::BackendSlot::new(31)
    }
    fn backend_name(&self) -> &'static str {
        "adaptive-scripted"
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
        match subproblem.name.as_str() {
            "timeout" => RepairResult::Timeout,
            "infeasible" => RepairResult::Infeasible {
                core: vec![ViolationKey::from("adaptive-core")],
            },
            "small" | "bad" => repaired_focus(subproblem, 3),
            "wide" | "good" => repaired_focus(subproblem, 0),
            other => repaired_focus(subproblem, if other.contains("good") { 0 } else { 3 }),
        }
    }
}

impl RepairBatchBackend for BackendByNeighborhood {
    fn batch_backend_name(&self) -> &'static str {
        self.backend_name()
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        self.capabilities()
    }

    fn repair_batch(&self, subproblem: &RepairSubproblem) -> RepairBatch {
        RepairBatch::from_repair_result(self.backend_name(), subproblem, self.repair(subproblem))
    }
}

fn repaired_focus(subproblem: &RepairSubproblem, focus: i64) -> RepairResult {
    let mut assignment = CpAssignment::default();
    assignment.insert(EntityId::from(FOCUS), focus);
    RepairResult::Repaired {
        evidence: vec![RepairEvidence::backend_diagnostic(format!(
            "adaptive-scripted:{}",
            subproblem.name
        ))],
        assignment: RepairAssignment::FiniteDomain(assignment),
        score_estimate: Some(normalized_score(focus.abs(), 0).score),
    }
}

#[test]
fn compound_sequence_reports_selector_identity_and_forwards_feedback() {
    let bad_feedback = Rc::new(RefCell::new(Vec::new()));
    let good_feedback = Rc::new(RefCell::new(Vec::new()));
    let mut selector = CompoundNeighborhoodSelector::sequence("compound")
        .with_slot(SelectorSlot::new(
            "bad-selector",
            RecordingSelector::new("bad", Rc::clone(&bad_feedback)),
        ))
        .with_slot(SelectorSlot::new(
            "good-selector",
            RecordingSelector::new("good", Rc::clone(&good_feedback)),
        ));
    let mut problem = ToyProblem::new(2);
    let backend = BackendByNeighborhood;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(7, 2),
    )
    .expect("LNS run should succeed");

    assert_eq!(report.iterations.len(), 2);
    assert_eq!(
        report.iterations[0].neighborhood.selector_id,
        Some(SelectorId::from("bad-selector"))
    );
    assert_eq!(
        report.iterations[1].neighborhood.selector_id,
        Some(SelectorId::from("good-selector"))
    );
    assert!(report.iterations[0].neighborhood.reason.contains(
        "compound-policy:sequence;slot-index:0;ticket:none;slot-weight:1;total-weight:2"
    ));
    assert_eq!(
        bad_feedback.borrow()[0].outcome,
        NeighborhoodOutcomeKind::Rejected
    );
    assert_eq!(
        good_feedback.borrow()[0].outcome,
        NeighborhoodOutcomeKind::NewBest
    );
    assert_eq!(
        selector.stats("bad-selector").map(|stats| stats.rejected),
        Some(1)
    );
    assert_eq!(
        selector.stats("good-selector").map(|stats| stats.new_best),
        Some(1)
    );
    assert_eq!(problem.focus, 0);
}

#[test]
fn weighted_selector_penalizes_timeout_and_tries_next_slot() {
    let mut selector = CompoundNeighborhoodSelector::weighted("compound")
        .with_slot(
            SelectorSlot::new(
                "slow-selector",
                RecordingSelector::new("timeout", Rc::new(RefCell::new(Vec::new()))),
            )
            .with_initial_weight(2),
        )
        .with_slot(SelectorSlot::new(
            "good-selector",
            RecordingSelector::new("good", Rc::new(RefCell::new(Vec::new()))),
        ));
    let mut problem = ToyProblem::new(2);
    let backend = BackendByNeighborhood;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(7, 2),
    )
    .expect("LNS run should succeed");

    assert_eq!(report.iterations.len(), 2);
    assert_eq!(
        report.iterations[0].neighborhood.selector_id,
        Some(SelectorId::from("slow-selector"))
    );
    assert_eq!(
        report.iterations[1].neighborhood.selector_id,
        Some(SelectorId::from("good-selector"))
    );
    assert!(
        report.iterations[0].neighborhood.reason.contains(
            "compound-policy:weighted;slot-index:0;ticket:0;slot-weight:2;total-weight:3"
        )
    );
    assert_eq!(selector.effective_weight("slow-selector"), Some(1));
    assert_eq!(
        selector.stats("slow-selector").map(|stats| stats.timeout),
        Some(1)
    );
    assert_eq!(problem.focus, 0);
    assert_eq!(report.stop_reason, StopReason::IterationLimit);
}

#[test]
fn weighted_selector_normalizes_cursor_after_weight_shrink() {
    let timeout_feedback = Rc::new(RefCell::new(Vec::new()));
    let mut selector = CompoundNeighborhoodSelector::weighted("compound")
        .with_slot(SelectorSlot::new("empty-selector", EmptySelector))
        .with_slot(
            SelectorSlot::new(
                "slow-selector",
                RecordingSelector::new("timeout", Rc::clone(&timeout_feedback)),
            )
            .with_initial_weight(2),
        );
    let mut problem = ToyProblem::new(2);
    let backend = BackendByNeighborhood;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(7, 2),
    )
    .expect("LNS run should succeed");

    assert_eq!(report.iterations.len(), 2);
    assert_eq!(
        report.iterations[0].neighborhood.selector_id,
        Some(SelectorId::from("slow-selector"))
    );
    assert_eq!(
        report.iterations[1].neighborhood.selector_id,
        Some(SelectorId::from("slow-selector"))
    );
    assert_eq!(timeout_feedback.borrow().len(), 2);
    assert_eq!(selector.effective_weight("slow-selector"), Some(1));
    assert_eq!(report.stop_reason, StopReason::NoAcceptedMove);
}

#[test]
#[should_panic(expected = "duplicate neighborhood selector ID")]
fn compound_selector_rejects_duplicate_slot_ids() {
    let _selector = CompoundNeighborhoodSelector::<ToyProblem>::sequence("compound")
        .with_slot(SelectorSlot::new("duplicate", EmptySelector))
        .with_slot(SelectorSlot::new(
            "duplicate",
            RecordingSelector::new("good", Rc::new(RefCell::new(Vec::new()))),
        ));
}

#[test]
#[should_panic(expected = "neighborhood selector ID must not be empty")]
fn selector_slot_rejects_empty_id() {
    let _slot: SelectorSlot<ToyProblem> = SelectorSlot::new("", EmptySelector);
}

#[test]
fn selector_feedback_can_expand_future_neighborhood() {
    let feedbacks = Rc::new(RefCell::new(Vec::new()));
    let mut selector = GrowingSelector::new(Rc::clone(&feedbacks));
    let mut problem = ToyProblem::new(2);
    let backend = BackendByNeighborhood;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(7, 2),
    )
    .expect("LNS run should succeed");

    assert_eq!(report.iterations.len(), 2);
    assert_eq!(report.iterations[0].neighborhood.name, "small");
    assert_eq!(report.iterations[1].neighborhood.name, "wide");
    assert_eq!(
        feedbacks.borrow().as_slice(),
        [
            NeighborhoodOutcomeKind::Rejected,
            NeighborhoodOutcomeKind::NewBest
        ]
    );
    assert_eq!(problem.focus, 0);
}
