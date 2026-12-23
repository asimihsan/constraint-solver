// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Behavior and contract checks for the opt-in phase-root search.

use std::{cell::Cell, rc::Rc};

use constraint_solver_core::{
    CpSolveBudget, DecisionEvidenceBoundedSelector, DestroyOperatorKind, DestroySeverity,
    LnsExplorationPhaseKind, LnsOperatorAction, LnsPhaseRootActionDomain, LnsPhaseRootActionEntry,
    LnsPhaseRootContext, LnsPhaseRootObserver, LnsRunError, MultiLevelAcceptancePolicyConfig,
    NeighborhoodFeedback, NeighborhoodSizeBucket, ProposalRealizationBound,
    ProposalRealizationBoundError, RepairMode, RepairPoolOptions, StateFingerprint,
    run_lns_with_phase_root_observer,
};

use super::*;

#[derive(Clone)]
struct ObservedSelector {
    inner: SweepSelector,
    actions: Vec<LnsOperatorAction>,
    projection_calls: Rc<Cell<u64>>,
    child_calls: Rc<Cell<u64>>,
}

impl ObservedSelector {
    fn new(names: Vec<&'static str>) -> Self {
        let actions = names
            .iter()
            .map(|name| LnsOperatorAction::new(*name, DestroyOperatorKind::domain(*name)))
            .collect();
        Self {
            inner: SweepSelector::new(names),
            actions,
            projection_calls: Rc::new(Cell::new(0)),
            child_calls: Rc::new(Cell::new(0)),
        }
    }
}

impl NeighborhoodSelector<PhaseToy> for ObservedSelector {
    fn selector_id(&self) -> &str {
        self.inner.selector_id()
    }

    fn select(&mut self, problem: &PhaseToy, iteration: u64, seed: u64) -> Option<Neighborhood> {
        self.child_calls.set(self.child_calls.get() + 1);
        self.inner.select(problem, iteration, seed)
    }

    fn exploration_sweep(
        &mut self,
        problem: &PhaseToy,
        iteration: u64,
        seed: u64,
        rounds: u64,
    ) -> Option<Vec<Neighborhood>> {
        self.child_calls.set(self.child_calls.get() + 1);
        self.inner
            .exploration_sweep(problem, iteration, seed, rounds)
    }

    fn feedback(&mut self, feedback: &NeighborhoodFeedback) {
        self.inner.feedback(feedback);
    }
}

impl DecisionEvidenceBoundedSelector<PhaseToy> for ObservedSelector {
    fn decision_evidence_proposal_bound(
        &self,
        _: &LnsOptions,
    ) -> Result<ProposalRealizationBound, ProposalRealizationBoundError> {
        Ok(ProposalRealizationBound {
            max_realized_proposals: 64,
            max_operator_visits: 64,
        })
    }
}

impl LnsPhaseRootActionDomain for ObservedSelector {
    fn phase_root_configured_actions(&self) -> Option<Vec<LnsOperatorAction>> {
        self.projection_calls.set(self.projection_calls.get() + 1);
        Some(self.actions.clone())
    }
}

#[derive(Default)]
struct Capture {
    contexts: Vec<LnsPhaseRootContext>,
    actions: Vec<Vec<LnsPhaseRootActionEntry>>,
    child_calls_at_callback: Vec<u64>,
    child_calls: Option<Rc<Cell<u64>>>,
}

impl Capture {
    fn observing(child_calls: Rc<Cell<u64>>) -> Self {
        Self {
            child_calls: Some(child_calls),
            ..Self::default()
        }
    }
}

impl LnsPhaseRootObserver<PhaseToy> for Capture {
    fn on_phase_root(
        &mut self,
        _problem: &PhaseToy,
        context: &LnsPhaseRootContext,
        actions: &[LnsPhaseRootActionEntry],
    ) {
        self.contexts.push(context.clone());
        self.actions.push(actions.to_vec());
        self.child_calls_at_callback
            .push(self.child_calls.as_ref().map_or(0, |calls| calls.get()));
    }
}

#[test]
fn opt_in_observes_before_children_and_preserves_ordinary_push_behavior() {
    let options = startup_options(1);
    let mut ordinary_problem = PhaseToy::new(10);
    let mut ordinary_selector = ObservedSelector::new(vec!["setup", "finish"]);
    let ordinary_backend = CountingBackend::default();
    let ordinary = run_lns(
        &mut ordinary_problem,
        &mut ordinary_selector,
        &ordinary_backend,
        options.clone(),
    )
    .expect("ordinary run");
    assert_eq!(ordinary_selector.projection_calls.get(), 0);

    let mut problem = PhaseToy::new(10);
    problem.record_search_observations();
    let mut selector = ObservedSelector::new(vec!["setup", "finish"]);
    let mut capture = Capture::observing(Rc::clone(&selector.child_calls));
    let observed_backend = CountingBackend::default();
    let observed = run_lns_with_phase_root_observer(
        &mut problem,
        &mut selector,
        &observed_backend,
        options,
        &mut NoopObserver,
        &mut capture,
    )
    .expect("observed run");

    problem.assert_search_observations(&observed);
    assert_eq!(ordinary, observed);
    assert_eq!(ordinary_problem, problem);
    assert_eq!(ordinary_selector.inner, selector.inner);
    assert_eq!(
        ordinary_selector.child_calls.get(),
        selector.child_calls.get()
    );
    assert_eq!(ordinary_backend.calls.get(), observed_backend.calls.get());
    assert_eq!(selector.projection_calls.get(), 1);
    assert_eq!(capture.child_calls_at_callback, [0]);
    assert_eq!(
        capture.contexts[0].phase_kind,
        LnsExplorationPhaseKind::Startup
    );
    assert_eq!(
        capture.contexts[0].root_fingerprint,
        StateFingerprint::from("focus:10")
    );
    assert_eq!(
        capture.actions[0]
            .iter()
            .map(|entry| entry.canonical_ordinal)
            .collect::<Vec<_>>(),
        [0, 1]
    );
    assert_eq!(
        capture.actions[0]
            .iter()
            .map(|entry| entry.action.operator_id.as_str())
            .collect::<Vec<_>>(),
        ["setup", "finish"]
    );
}

#[test]
fn restart_contexts_match_reports_and_continuation_prefixes_add_no_callbacks() {
    let mut problem = PhaseToy::new(10);
    let mut selector = ObservedSelector::new(vec!["setup", "noise", "bad"]);
    let mut capture = Capture::default();
    let report = run_lns_with_phase_root_observer(
        &mut problem,
        &mut selector,
        &PhaseBackend,
        restart_options(),
        &mut NoopObserver,
        &mut capture,
    )
    .expect("restart run");

    assert_eq!(capture.contexts.len(), report.exploration_phases.len());
    for (context, phase) in capture.contexts.iter().zip(&report.exploration_phases) {
        assert_eq!(context.phase_kind, phase.phase_kind);
        assert_eq!(context.phase_instance_ordinal, phase.phase_instance_ordinal);
        assert_eq!(context.outer_iteration, phase.iteration);
        assert_eq!(context.root_score, phase.root_score);
        assert_eq!(
            Some(&context.root_fingerprint),
            phase.root_fingerprint.as_ref()
        );
    }
    assert!(
        capture
            .contexts
            .iter()
            .any(|context| context.phase_kind == LnsExplorationPhaseKind::Restart)
    );

    let mut depth_problem = PhaseToy::new(10);
    let mut depth_selector = ObservedSelector::new(vec!["setup", "finish"]);
    let mut depth_capture = Capture::default();
    let depth_report = run_lns_with_phase_root_observer(
        &mut depth_problem,
        &mut depth_selector,
        &PhaseBackend,
        startup_options(2),
        &mut NoopObserver,
        &mut depth_capture,
    )
    .expect("depth-two run");
    assert!(
        depth_report
            .exploration_phases
            .iter()
            .flat_map(|phase| &phase.probes)
            .any(|probe| probe.sequence_depth == 2)
    );
    assert_eq!(
        depth_capture.contexts.len(),
        depth_report.exploration_phases.len()
    );
    assert_eq!(depth_capture.contexts.len(), 1);
}

#[test]
fn phase_root_entries_preserve_complete_action_and_ordinal() {
    let base = complete_action();
    let entry = LnsPhaseRootActionEntry::new(99, base.clone());
    assert_eq!(entry.canonical_ordinal, 99);
    assert_eq!(entry.action, base);
}

#[test]
fn unavailable_root_identity_emits_terminal_report_without_a_callback() {
    for missing_snapshot in [true, false] {
        let mut problem = PhaseToy::new(10);
        problem.snapshot_available = !missing_snapshot;
        problem.fingerprint_available = missing_snapshot;
        let mut selector = ObservedSelector::new(vec!["setup"]);
        let mut capture = Capture::default();
        let report = run_lns_with_phase_root_observer(
            &mut problem,
            &mut selector,
            &PhaseBackend,
            startup_options(1),
            &mut NoopObserver,
            &mut capture,
        )
        .expect("typed terminal phase");
        assert_eq!(report.exploration_phases.len(), 1);
        assert_eq!(
            capture.contexts,
            Vec::<constraint_solver_core::LnsPhaseRootContext>::new()
        );
    }
}

#[test]
fn unsupported_projection_fails_before_selection_or_problem_work() {
    let mut problem = PhaseToy::new(10);
    let original = problem.clone();
    let mut selector = UnsupportedSelector::default();
    let mut capture = Capture::default();
    let error = run_lns_with_phase_root_observer(
        &mut problem,
        &mut selector,
        &PhaseBackend,
        LnsOptions::synthetic(1, 1),
        &mut NoopObserver,
        &mut capture,
    )
    .expect_err("unsupported action projection must fail closed");
    assert!(matches!(error, LnsRunError::PhaseRootObservation(_)));
    assert_eq!(problem, original);
    assert_eq!(selector.child_calls.get(), 0);
    assert_eq!(
        capture.contexts,
        Vec::<constraint_solver_core::LnsPhaseRootContext>::new()
    );
}

#[test]
fn later_child_outcomes_do_not_change_the_root_observation() {
    let normal = observe_with_backend(&OutcomeBackend::Normal);
    let timeout = observe_with_backend(&OutcomeBackend::Timeout);
    assert_eq!(normal, timeout);
}

fn startup_options(max_sequence_depth: u8) -> LnsOptions {
    LnsOptions::synthetic(7, 1).with_exploration(
        LnsExplorationConfig::disabled()
            .with_startup_iterations(4)
            .with_operator_repeat_attempts(1)
            .with_max_sequence_depth(max_sequence_depth),
    )
}

fn restart_options() -> LnsOptions {
    LnsOptions::synthetic(17, 8)
        .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
        .with_archive(
            LnsArchiveOptions::elite(2)
                .with_selection_policy(LnsArchiveSelectionPolicy::RoundRobinElite)
                .with_restart_after_non_improving_iterations(1),
        )
        .with_exploration(
            LnsExplorationConfig::disabled()
                .with_restart_iterations(1)
                .with_operator_repeat_attempts(1)
                .with_max_sequence_depth(1)
                .with_acceptance_thresholds(two_level_thresholds(1, 0)),
        )
}

fn complete_action() -> LnsOperatorAction {
    let mut action =
        LnsOperatorAction::new("operator:base", DestroyOperatorKind::domain("destroy:base"));
    action.repair_operator_id = "repair:base".into();
    action.repair_config_id = "repair-config:base".into();
    action.size_bucket = Some(NeighborhoodSizeBucket::Small);
    action.destroy_severity = Some(DestroySeverity::Light);
    action.repair_mode = Some(RepairMode::Feasibility);
    action.repair_budget = Some(CpSolveBudget::assignment_limit(1));
    action.repair_pool = Some(RepairPoolOptions::one());
    action
}

#[derive(Default)]
struct UnsupportedSelector {
    child_calls: Cell<u64>,
}

impl NeighborhoodSelector<PhaseToy> for UnsupportedSelector {
    fn selector_id(&self) -> &str {
        "unsupported"
    }
    fn select(&mut self, _: &PhaseToy, _: u64, _: u64) -> Option<Neighborhood> {
        self.child_calls.set(self.child_calls.get() + 1);
        None
    }
}

impl DecisionEvidenceBoundedSelector<PhaseToy> for UnsupportedSelector {
    fn decision_evidence_proposal_bound(
        &self,
        _: &LnsOptions,
    ) -> Result<ProposalRealizationBound, ProposalRealizationBoundError> {
        Ok(ProposalRealizationBound {
            max_realized_proposals: 1,
            max_operator_visits: 1,
        })
    }
}

impl LnsPhaseRootActionDomain for UnsupportedSelector {
    fn phase_root_configured_actions(&self) -> Option<Vec<LnsOperatorAction>> {
        None
    }
}

enum OutcomeBackend {
    Normal,
    Timeout,
}

#[derive(Default)]
struct CountingBackend {
    calls: Cell<u64>,
}

impl RepairBatchBackend for CountingBackend {
    fn batch_backend_name(&self) -> &'static str {
        PhaseBackend.batch_backend_name()
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        PhaseBackend.batch_capabilities()
    }

    fn repair_batch(&self, subproblem: &RepairSubproblem) -> RepairBatch {
        self.calls.set(self.calls.get() + 1);
        PhaseBackend.repair_batch(subproblem)
    }
}

impl RepairBatchBackend for OutcomeBackend {
    fn batch_backend_name(&self) -> &'static str {
        "outcome-backend"
    }
    fn batch_capabilities(&self) -> RepairCapabilities {
        PhaseBackend.batch_capabilities()
    }
    fn repair_batch(&self, subproblem: &RepairSubproblem) -> RepairBatch {
        match self {
            Self::Normal => PhaseBackend.repair_batch(subproblem),
            Self::Timeout => RepairBatch::timeout(),
        }
    }
}

fn observe_with_backend(
    backend: &OutcomeBackend,
) -> Vec<(LnsPhaseRootContext, Vec<LnsPhaseRootActionEntry>)> {
    let mut problem = PhaseToy::new(10);
    let mut selector = ObservedSelector::new(vec!["setup", "finish"]);
    let mut capture = Capture::default();
    run_lns_with_phase_root_observer(
        &mut problem,
        &mut selector,
        backend,
        startup_options(1),
        &mut NoopObserver,
        &mut capture,
    )
    .expect("outcome run");
    capture.contexts.into_iter().zip(capture.actions).collect()
}
