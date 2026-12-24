// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Composition contract for decision/objective evidence and phase-root observation.

use super::*;
use crate::capacity_contracts::{ScriptedEvaluator, objective_context, objective_score};
use constraint_solver_core::{
    LnsArchiveOptions, LnsExplorationConfig, LnsLifecycleRestoreOutcome, LnsOperatorAction,
    LnsPhaseRootActionDomain, LnsPhaseRootActionEntry, LnsPhaseRootContext, LnsPhaseRootObserver,
    LnsRestoreScore, OperatorSelectionTranscript, ProposalRealizationBound,
    ProposalRealizationBoundError, run_lns_with_decision_and_objective_evidence,
    run_lns_with_decision_objective_and_phase_root_evidence,
};
use std::{cell::Cell, rc::Rc};

struct CountingBackend<'backend> {
    inner: &'backend BatchBackend,
    calls: Rc<Cell<usize>>,
}

impl<'backend> CountingBackend<'backend> {
    fn new(inner: &'backend BatchBackend) -> Self {
        Self {
            inner,
            calls: Rc::new(Cell::new(0)),
        }
    }
}

impl RepairBatchBackend for CountingBackend<'_> {
    fn batch_backend_name(&self) -> &'static str {
        self.inner.batch_backend_name()
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        self.inner.batch_capabilities()
    }

    fn repair_batch(&self, subproblem: &RepairSubproblem) -> RepairBatch {
        self.calls.set(self.calls.get() + 1);
        self.inner.repair_batch(subproblem)
    }
}

#[derive(Default)]
struct PhaseRoots {
    roots: Vec<(LnsPhaseRootContext, Vec<LnsPhaseRootActionEntry>)>,
    plans: Vec<(u64, u32)>,
    sweeps: Vec<(LnsPhaseRootContext, OperatorSelectionTranscript)>,
    backend_calls: Option<Rc<Cell<usize>>>,
    backend_calls_at_sweep: Vec<usize>,
    selector_calls: Option<Rc<Cell<usize>>>,
    selector_calls_at_plan: Vec<usize>,
}

impl LnsPhaseRootObserver<MultiRepairProblem> for PhaseRoots {
    fn on_phase_root(
        &mut self,
        _problem: &MultiRepairProblem,
        context: &LnsPhaseRootContext,
        actions: &[LnsPhaseRootActionEntry],
    ) {
        self.roots.push((context.clone(), actions.to_vec()));
    }

    fn on_phase_root_plan(
        &mut self,
        problem: &MultiRepairProblem,
        context: &LnsPhaseRootContext,
        actions: &[LnsPhaseRootActionEntry],
        repeat_count: u32,
    ) {
        self.on_phase_root(problem, context, actions);
        if let Some(calls) = &self.selector_calls {
            self.selector_calls_at_plan.push(calls.get());
        }
        self.plans
            .push((context.phase_instance_ordinal, repeat_count));
    }

    fn on_phase_root_sweep(
        &mut self,
        context: &LnsPhaseRootContext,
        transcript: &OperatorSelectionTranscript,
    ) {
        self.sweeps.push((context.clone(), transcript.clone()));
        if let Some(calls) = &self.backend_calls {
            self.backend_calls_at_sweep.push(calls.get());
        }
    }
}

fn objective_phase_fixture() -> (MultiRepairProblem, NamedSelector, BatchBackend, LnsOptions) {
    (
        MultiRepairProblem::new(10).with_fingerprints(),
        NamedSelector::new(vec!["pool"]),
        BatchBackend::new(vec![(
            "pool",
            vec![CandidateSpec::new("candidate:pool", 5, 0)],
        )]),
        LnsOptions::synthetic(19, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_operator_repeat_attempts(1),
        ),
    )
}

#[test]
fn phase_observer_preserves_complete_decision_and_objective_evidence() {
    let (mut ordinary_problem, mut ordinary_selector, backend, options) = objective_phase_fixture();
    let ordinary_backend = CountingBackend::new(&backend);
    let mut ordinary_evaluator = ScriptedEvaluator::valid();
    let mut ordinary_observer = RecordingObserver::default();
    let ordinary = run_lns_with_decision_and_objective_evidence(
        &mut ordinary_problem,
        &mut ordinary_selector,
        &ordinary_backend,
        options.clone(),
        objective_context("run:objective-phase-root"),
        &mut ordinary_evaluator,
        &mut ordinary_observer,
    )
    .expect("ordinary objective evidence");

    let (mut observed_problem, mut observed_selector, _, _) = objective_phase_fixture();
    let observed_backend = CountingBackend::new(&backend);
    let mut observed_evaluator = ScriptedEvaluator::valid();
    let mut observed_observer = RecordingObserver::default();
    let mut roots = PhaseRoots::default();
    let observed = run_lns_with_decision_objective_and_phase_root_evidence(
        &mut observed_problem,
        &mut observed_selector,
        &observed_backend,
        options,
        objective_context("run:objective-phase-root"),
        &mut observed_evaluator,
        &mut observed_observer,
        &mut roots,
    )
    .expect("composed objective evidence");

    assert_eq!(ordinary, observed);
    assert_eq!(
        ordinary_problem.test_mutation_state(),
        observed_problem.test_mutation_state()
    );
    assert_eq!(
        ordinary_selector.test_state(),
        observed_selector.test_state()
    );
    assert_eq!(ordinary_backend.calls.get(), observed_backend.calls.get());
    assert_eq!(ordinary_selector.phase_projection_calls(), 0);
    assert_eq!(observed_selector.phase_projection_calls(), 1);
    assert_eq!(ordinary_evaluator.calls, observed_evaluator.calls);
    assert_eq!(ordinary_observer.events(), observed_observer.events());
    assert_eq!(roots.roots.len(), 1);
    assert_eq!(roots.roots[0].1.len(), 1);

    let exploration_rows = observed
        .exploration_phases
        .iter()
        .flat_map(|phase| &phase.probes)
        .flat_map(|probe| &probe.steps)
        .flat_map(|step| &step.candidate_evaluations)
        .collect::<Vec<_>>();
    assert_ne!(
        exploration_rows,
        Vec::<&constraint_solver_core::RepairCandidateEvaluation>::new()
    );
    for evaluation in exploration_rows {
        assert!(evaluation.objective_evidence().is_some());
        let wire = serde_json::to_vec(evaluation).expect("encode exploration candidate");
        let decoded: constraint_solver_core::RepairCandidateEvaluation =
            serde_json::from_slice(&wire).expect("decode exploration candidate");
        assert!(decoded.objective_evidence().is_none());
        assert_ne!(&decoded, evaluation);
        assert_eq!(
            serde_json::to_vec(&decoded).expect("encode decoded candidate"),
            wire
        );
    }
}

struct OneNeighborhoodSelector {
    calls: Rc<Cell<usize>>,
}

impl constraint_solver_core::NeighborhoodSelector<MultiRepairProblem> for OneNeighborhoodSelector {
    fn selector_id(&self) -> &str {
        "one-neighborhood"
    }

    fn select(
        &mut self,
        _problem: &MultiRepairProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<constraint_solver_core::Neighborhood> {
        let calls = self.calls.get();
        self.calls.set(calls + 1);
        (calls == 0).then(|| {
            constraint_solver_core::Neighborhood::new(
                "pool",
                vec![constraint_solver_core::EntityId::from(
                    crate::lns_memory_support::FOCUS,
                )],
            )
        })
    }
}

#[test]
fn root_sweep_observes_empty_repeats_before_repair() {
    use constraint_solver_core::{
        DestroyOperatorKind, LnsOperatorSelector, OperatorSelectionAttemptOutcomeDraft,
        OperatorSelectionSlot, RepairPoolOptions,
    };

    let (mut problem, _, backend, _) = objective_phase_fixture();
    let backend = CountingBackend::new(&backend);
    let mut action = LnsOperatorAction::new("operator:pool", DestroyOperatorKind::domain("pool"));
    action.repair_pool = Some(RepairPoolOptions::one());
    let selector_calls = Rc::new(Cell::new(0));
    let mut selector = LnsOperatorSelector::round_robin("root-witness")
        .with_slot(
            OperatorSelectionSlot::new(
                action,
                OneNeighborhoodSelector {
                    calls: Rc::clone(&selector_calls),
                },
            )
            .expect("valid slot"),
        )
        .expect("valid portfolio");
    let options = LnsOptions::synthetic(19, 1).with_exploration(
        LnsExplorationConfig::disabled()
            .with_startup_iterations(1)
            .with_max_sequence_depth(1)
            .with_operator_repeat_attempts(2),
    );
    let mut roots = PhaseRoots {
        backend_calls: Some(Rc::clone(&backend.calls)),
        selector_calls: Some(Rc::clone(&selector_calls)),
        ..PhaseRoots::default()
    };
    let report = run_lns_with_decision_objective_and_phase_root_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        objective_context("run:two-repeat-root-witness"),
        &mut ScriptedEvaluator::valid(),
        &mut RecordingObserver::default(),
        &mut roots,
    )
    .expect("observed root sweep");

    assert_eq!(roots.roots.len(), 1);
    let (root, actions) = &roots.roots[0];
    assert_eq!(actions.len(), 1);
    assert_eq!(roots.plans, [(root.phase_instance_ordinal, 2)]);
    assert_eq!(roots.selector_calls_at_plan, [0]);
    assert_eq!(roots.backend_calls_at_sweep, [0]);
    assert!(backend.calls.get() > 0);
    assert_eq!(roots.sweeps.len(), 1);
    let (observed_root, transcript) = &roots.sweeps[0];
    assert_eq!(observed_root, root);
    assert_eq!(transcript.attempts.len(), 2);
    assert_eq!(transcript.attempts[0].occurrence.sweep_round, Some(0));
    assert_eq!(transcript.attempts[1].occurrence.sweep_round, Some(1));
    assert!(transcript.attempts[0].selected_receipt.is_some());
    assert!(transcript.attempts[1].selected_receipt.is_none());
    assert!(matches!(
        transcript.attempts[1].outcome,
        OperatorSelectionAttemptOutcomeDraft::Ineligible { .. }
    ));
    for attempt in &transcript.attempts {
        assert_eq!(attempt.action, actions[0].action);
    }
    assert_eq!(report.exploration_phases[0].probes.len(), 1);
}

#[test]
fn composed_objective_restart_roots_match_authoritative_phase_reports() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["pool-a", "pool-b", "pool-c"]);
    let backend = BatchBackend::new(vec![
        ("pool-a", vec![CandidateSpec::new("candidate:a", 0, 10)]),
        ("pool-b", vec![CandidateSpec::new("candidate:b", 0, 10)]),
        ("pool-c", vec![CandidateSpec::new("candidate:c", 0, 10)]),
    ]);
    let options = LnsOptions::synthetic(17, 3)
        .with_archive(LnsArchiveOptions::elite(2).with_restart_after_non_improving_iterations(1))
        .with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_restart_iterations(1)
                .with_operator_repeat_attempts(1),
        );
    let mut roots = PhaseRoots::default();
    let report = run_lns_with_decision_objective_and_phase_root_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        objective_context("run:objective-phase-restart"),
        &mut ScriptedEvaluator::valid(),
        &mut RecordingObserver::default(),
        &mut roots,
    )
    .expect("objective-aware restart roots");

    assert_eq!(roots.roots.len(), report.exploration_phases.len());
    for ((context, actions), phase) in roots.roots.iter().zip(&report.exploration_phases) {
        assert_eq!(context.phase_kind, phase.phase_kind);
        assert_eq!(context.phase_instance_ordinal, phase.phase_instance_ordinal);
        assert_eq!(context.outer_iteration, phase.iteration);
        assert_eq!(context.root_score, phase.root_score);
        assert_eq!(
            Some(&context.root_fingerprint),
            phase.root_fingerprint.as_ref()
        );
        assert_eq!(actions.len(), 3);
    }
    assert!(roots.roots.iter().any(|(context, _)| {
        context.phase_kind == constraint_solver_core::LnsExplorationPhaseKind::Restart
    }));
}

#[derive(Default)]
struct MissingDomainSelector {
    selection_calls: Cell<usize>,
    capacity_calls: Cell<usize>,
}

impl constraint_solver_core::NeighborhoodSelector<MultiRepairProblem> for MissingDomainSelector {
    fn selector_id(&self) -> &str {
        "missing-domain"
    }

    fn select(
        &mut self,
        _problem: &MultiRepairProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<constraint_solver_core::Neighborhood> {
        self.selection_calls.set(self.selection_calls.get() + 1);
        None
    }
}

impl constraint_solver_core::DecisionEvidenceBoundedSelector<MultiRepairProblem>
    for MissingDomainSelector
{
    fn decision_evidence_proposal_bound(
        &self,
        _options: &LnsOptions,
    ) -> Result<ProposalRealizationBound, ProposalRealizationBoundError> {
        self.capacity_calls.set(self.capacity_calls.get() + 1);
        Ok(ProposalRealizationBound {
            max_realized_proposals: 1,
            max_operator_visits: 1,
        })
    }
}

impl LnsPhaseRootActionDomain for MissingDomainSelector {
    fn phase_root_configured_actions(&self) -> Option<Vec<LnsOperatorAction>> {
        None
    }
}

#[test]
fn missing_action_domain_refuses_before_capacity_objective_or_callbacks() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut evaluator = ScriptedEvaluator::valid();
    let mut roots = PhaseRoots::default();
    let mut selector = MissingDomainSelector::default();
    let error = run_lns_with_decision_objective_and_phase_root_evidence(
        &mut problem,
        &mut selector,
        &BatchBackend::new(Vec::new()),
        LnsOptions::synthetic(19, 1),
        objective_context("run:missing-phase-domain"),
        &mut evaluator,
        &mut RecordingObserver::default(),
        &mut roots,
    )
    .expect_err("missing action domain must fail closed");
    assert!(matches!(
        error,
        constraint_solver_core::LnsRunError::PhaseRootObservation(_)
    ));
    assert_eq!(evaluator.calls, 0);
    assert_eq!(roots.roots.as_slice(), []);
    assert_eq!(selector.capacity_calls.get(), 0);
    assert_eq!(selector.selection_calls.get(), 0);
}

#[test]
fn objective_exploration_restore_mismatch_compensates_prior_pair_once() {
    let mut problem = MultiRepairProblem::new(10)
        .with_fingerprints()
        .with_restore_offsets(vec![1, 0]);
    let mut selector = NamedSelector::new(vec!["root"]);
    let backend = BatchBackend::new(vec![(
        "root",
        vec![CandidateSpec::new("candidate:root", 8, 2)],
    )]);
    let options = LnsOptions::synthetic(17, 1).with_exploration(
        LnsExplorationConfig::disabled()
            .with_startup_iterations(1)
            .with_operator_repeat_attempts(1),
    );
    let mut evaluator = ScriptedEvaluator::valid();
    let mut observer = RecordingObserver::default();
    let error = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        objective_context("run:exploration-restore-mismatch"),
        &mut evaluator,
        &mut observer,
    )
    .expect_err("restore mismatch must terminate after compensation");

    assert_eq!(
        error,
        constraint_solver_core::LnsRunError::ExplorationObjectiveRestore(
            constraint_solver_core::ExplorationObjectiveRestoreError {
                primary: constraint_solver_core::ObjectiveRestoreCaptureError::ScoreMismatch,
                compensation: None,
            }
        )
    );
    assert_eq!(
        evaluator.calls, 3,
        "run start, failed restore, compensation"
    );
    assert_eq!(
        observed_restores(&observer),
        [
            (
                LnsLifecycleRestoreOutcome::ScoreMismatch,
                &LnsRestoreScore::Observed(objective_score(10)),
                &LnsRestoreScore::Observed(objective_score(11)),
            ),
            (
                LnsLifecycleRestoreOutcome::CompensatedPreviousState,
                &LnsRestoreScore::Observed(objective_score(11)),
                &LnsRestoreScore::Observed(objective_score(10)),
            ),
        ],
        "the failure and recovery carry actual observations"
    );
    assert_eq!(problem.focus, 10);
}

#[test]
fn objective_exploration_refuses_same_score_compensation_with_wrong_identity() {
    use constraint_solver_core::{
        ExplorationObjectiveRestoreError, LnsRunError, ObjectiveRestoreCaptureError,
    };
    let mut problem = MultiRepairProblem::new(10)
        .with_fingerprints()
        .with_restore_fingerprint_overrides(vec![Some("wrong-root"), Some("wrong-compensation")]);
    let mut selector = NamedSelector::new(vec!["root"]);
    let backend = BatchBackend::new(vec![(
        "root",
        vec![CandidateSpec::new("candidate:root", 8, 2)],
    )]);
    let options = LnsOptions::synthetic(17, 1).with_exploration(
        LnsExplorationConfig::disabled()
            .with_startup_iterations(1)
            .with_operator_repeat_attempts(1),
    );
    let mut observer = RecordingObserver::default();
    let error = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        objective_context("run:exploration-compensation-identity"),
        &mut ScriptedEvaluator::valid(),
        &mut observer,
    )
    .expect_err("the prior objective pair alone cannot prove domain recovery");
    assert_eq!(
        error,
        LnsRunError::ExplorationObjectiveRestore(ExplorationObjectiveRestoreError {
            primary: ObjectiveRestoreCaptureError::FingerprintMismatch,
            compensation: Some(ObjectiveRestoreCaptureError::FingerprintMismatch),
        })
    );
    assert_eq!(
        observed_restores(&observer)
            .iter()
            .map(|(outcome, _, _)| *outcome)
            .collect::<Vec<_>>(),
        [LnsLifecycleRestoreOutcome::FingerprintMismatch; 2],
        "equal objective scores cannot prove the requested state identity"
    );
    assert_eq!(problem.focus, 10);
}

#[test]
fn objective_exploration_validates_root_and_selected_trajectory_pairs() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["root"]);
    let backend = BatchBackend::new(vec![(
        "root",
        vec![CandidateSpec::new("candidate:root", 8, 2)],
    )]);
    let options = LnsOptions::synthetic(17, 1).with_exploration(
        LnsExplorationConfig::disabled()
            .with_startup_iterations(1)
            .with_operator_repeat_attempts(1),
    );
    let mut evaluator = ScriptedEvaluator::valid();
    let report = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        objective_context("run:exploration-restore-valid"),
        &mut evaluator,
        &mut RecordingObserver::default(),
    )
    .expect("objective exploration run");

    assert_eq!(problem.focus, 8);
    assert_eq!(report.best_score, objective_score(8));
    assert!(evaluator.calls >= 5, "run, restore, trial, commit, install");
}

#[test]
fn objective_root_capture_failure_never_reports_a_guessed_score() {
    let (mut problem, mut selector, backend, options) = objective_phase_fixture();
    problem.restore_offsets = vec![1, 0];
    let mut observer = RecordingObserver::default();
    let error = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        objective_context("run:exploration-restore-unavailable-score"),
        &mut ScriptedEvaluator::failing_at(2),
        &mut observer,
    )
    .expect_err("capture failure refuses the requested root");
    let primary = constraint_solver_core::ObjectiveRestoreCaptureError::Capture {
        source: constraint_solver_core::ObjectiveObservationCaptureError::evaluation_failed(
            "scripted capture failure",
        ),
    };
    assert_eq!(
        error,
        constraint_solver_core::LnsRunError::ExplorationObjectiveRestore(
            constraint_solver_core::ExplorationObjectiveRestoreError {
                primary: primary.clone(),
                compensation: None,
            }
        ),
        "the captured failure must retain its objective cause"
    );
    let missing = LnsRestoreScore::Unavailable(Box::new(primary));
    assert_eq!(
        observed_restores(&observer),
        [
            (
                LnsLifecycleRestoreOutcome::ScoreMismatch,
                &LnsRestoreScore::Observed(objective_score(10)),
                &missing,
            ),
            (
                LnsLifecycleRestoreOutcome::CompensatedPreviousState,
                &missing,
                &LnsRestoreScore::Observed(objective_score(10)),
            ),
        ],
        "the same unavailable observation joins root failure and recovery"
    );
}

fn observed_restores(
    observer: &RecordingObserver,
) -> Vec<(
    LnsLifecycleRestoreOutcome,
    &LnsRestoreScore,
    &LnsRestoreScore,
)> {
    observer
        .events()
        .iter()
        .filter_map(|event| {
            if let LnsLifecycleEvent::ExplorationRootRestore { identity, outcome } = event {
                Some((*outcome, &identity.pre_score, &identity.post_score))
            } else {
                None
            }
        })
        .collect()
}
