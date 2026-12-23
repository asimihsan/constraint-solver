// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Barren real phases preserve completed horizons, checkpoints and terminal causes.

use super::*;
use constraint_solver_core::{LnsReport, NeighborhoodFeedback, StopReason};
use constraint_solver_model::exploration_phase_validation::PhaseDecisionMismatchOperands;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Sweep {
    Empty,
    Rejected,
    Unavailable,
    ContinuationUnavailable,
}

struct RecordingBarrenSelector {
    sweep: Sweep,
    stop_at: Option<u64>,
    ordinary: Vec<u64>,
    feedback: Vec<NeighborhoodFeedback>,
}

impl NeighborhoodSelector<PhaseToy> for RecordingBarrenSelector {
    fn select(&mut self, _problem: &PhaseToy, iteration: u64, _seed: u64) -> Option<Neighborhood> {
        self.ordinary.push(iteration);
        (self.stop_at != Some(iteration)).then(|| neighborhood("setup"))
    }

    fn exploration_sweep(
        &mut self,
        problem: &PhaseToy,
        _iteration: u64,
        _seed: u64,
        _rounds: u64,
    ) -> Option<Vec<Neighborhood>> {
        match self.sweep {
            Sweep::Empty => Some(Vec::new()),
            // The real backend proposes 11 from 10 or 9 from 8: neither improves.
            Sweep::Rejected => Some(vec![neighborhood("noise")]),
            Sweep::Unavailable => None,
            Sweep::ContinuationUnavailable => {
                (problem.focus == 10).then(|| vec![neighborhood("setup")])
            }
        }
    }

    fn feedback(&mut self, feedback: &NeighborhoodFeedback) {
        self.feedback.push(feedback.clone());
    }
}

fn options() -> LnsOptions {
    LnsOptions::synthetic(71, 8)
        .with_archive(
            LnsArchiveOptions::elite(2)
                .with_selection_policy(LnsArchiveSelectionPolicy::RoundRobinElite)
                .with_restart_after_non_improving_iterations(1),
        )
        .with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_restart_iterations(1)
                .with_operator_repeat_attempts(1)
                .with_max_sequence_depth(1),
        )
}

fn run(
    sweep: Sweep,
    options: LnsOptions,
    stop_at: Option<u64>,
) -> (LnsReport, RecordingBarrenSelector) {
    let mut problem = PhaseToy::new(10);
    problem.record_search_observations();
    let mut selector = RecordingBarrenSelector {
        sweep,
        stop_at,
        ordinary: Vec::new(),
        feedback: Vec::new(),
    };
    let report = run_lns(&mut problem, &mut selector, &PhaseBackend, options)
        .expect("actual phase and ordinary orchestration");
    problem.assert_search_observations(&report);
    (report, selector)
}

#[test]
fn barren_startup_and_restart_phases_do_not_spend_completed_iteration_slots() {
    for (sweep, expected) in [
        (Sweep::Empty, LnsExplorationPhaseDecision::NoEligibleProbes),
        (
            Sweep::Rejected,
            LnsExplorationPhaseDecision::NoAcceptedProbe,
        ),
    ] {
        let (report, selector) = run(sweep, options(), None);
        assert_eq!(report.stop_reason, StopReason::IterationLimit);
        assert_eq!(report.iterations.len(), 8);
        assert_eq!(selector.ordinary, (0..8).collect::<Vec<_>>());
        assert_eq!(
            report
                .iterations
                .iter()
                .map(|step| step.iteration)
                .collect::<Vec<_>>(),
            selector.ordinary,
        );
        assert!(
            report
                .exploration_phases
                .iter()
                .any(|phase| phase.phase_kind == LnsExplorationPhaseKind::Restart)
        );
        assert!(report.exploration_phases.len() <= report.iterations.len());
        for phase in &report.exploration_phases {
            assert_eq!(phase.decision, expected);
            assert!(phase.selected_probe_index.is_none());
            phase
                .validate()
                .expect("whole real barren phase remains valid");
            if sweep == Sweep::Rejected {
                assert_ne!(
                    phase.probes,
                    Vec::<constraint_solver_core::LnsExplorationProbeReport>::new()
                );
                assert!(phase.probes.iter().all(|probe| !probe.committed));
            } else {
                assert_eq!(
                    phase.probes,
                    Vec::<constraint_solver_core::LnsExplorationProbeReport>::new()
                );
            }
        }
    }
}

#[test]
fn checkpoints_remain_whole_report_and_feedback_prefixes_across_barren_phases() {
    for sweep in [Sweep::Empty, Sweep::Rejected] {
        let (full, full_selector) = run(sweep, options(), None);
        for (checkpoint, count) in [(1, 1), (4, 4), (7, 7)] {
            let (partial, selector) = run(
                sweep,
                options().with_checkpoint_iterations(checkpoint),
                None,
            );
            assert_eq!(partial.stop_reason, StopReason::CheckpointReached);
            assert_eq!(partial.iterations, full.iterations[..count]);
            assert_eq!(selector.ordinary, full_selector.ordinary[..count]);
            assert_eq!(
                selector.feedback,
                full_selector.feedback[..selector.feedback.len()]
            );
            assert!(
                selector
                    .feedback
                    .iter()
                    .all(|feedback| feedback.budget_iterations == 8)
            );
            let phases = full
                .exploration_phases
                .iter()
                .filter(|phase| phase.iteration < checkpoint)
                .cloned()
                .collect::<Vec<_>>();
            assert_eq!(partial.exploration_phases, phases);
        }
    }
}

#[test]
fn unavailable_phase_and_ordinary_selector_stop_keep_their_real_stop_reasons() {
    let (unavailable, selector) = run(Sweep::Unavailable, options(), None);
    assert_eq!(unavailable.stop_reason, StopReason::BackendUnavailable);
    assert_eq!(
        unavailable.iterations,
        Vec::<constraint_solver_core::LnsIterationReport>::new()
    );
    assert_eq!(selector.ordinary, Vec::<u64>::new());
    assert_eq!(
        unavailable.exploration_phases[0].decision,
        LnsExplorationPhaseDecision::UnsupportedSelector
    );
    let (stopped, stopped_selector) = run(
        Sweep::Empty,
        options().with_checkpoint_iterations(7),
        Some(4),
    );
    assert_eq!(stopped.stop_reason, StopReason::NoAcceptedMove);
    assert_eq!(stopped.terminal_selector_ineligible_iteration, Some(4));
    assert_eq!(stopped.iterations.len(), 4);
    assert_eq!(stopped_selector.ordinary, vec![0, 1, 2, 3, 4]);
}

#[test]
fn unsupported_continuation_retains_the_probes_that_ran() {
    let config = LnsExplorationConfig::disabled()
        .with_startup_iterations(4)
        .with_operator_repeat_attempts(1)
        .with_max_sequence_depth(2);
    let (report, selector) = run(
        Sweep::ContinuationUnavailable,
        LnsOptions::synthetic(71, 8).with_exploration(config),
        None,
    );
    assert_eq!(report.stop_reason, StopReason::BackendUnavailable);
    assert_eq!(
        report.iterations,
        Vec::<constraint_solver_core::LnsIterationReport>::new()
    );
    assert_eq!(selector.ordinary, Vec::<u64>::new());
    let [phase] = report.exploration_phases.as_slice() else {
        panic!("expected exactly one exploration phase");
    };
    assert_eq!(
        phase.decision,
        LnsExplorationPhaseDecision::UnsupportedContinuation
    );
    let [root_probe] = phase.probes.as_slice() else {
        panic!("expected exactly the evaluated root probe");
    };
    assert_eq!(root_probe.outcome, LnsExplorationProbeOutcome::Accepted);
    assert!(phase.selected_probe_index.is_none());
    phase
        .validate()
        .expect("uncommitted phase retains evaluated probes");

    for (depth, budget) in [
        (1, phase.non_singleton_probe_budget),
        (phase.max_sequence_depth, 0),
    ] {
        let mut impossible = phase.clone();
        impossible.max_sequence_depth = depth;
        impossible.non_singleton_probe_budget = budget;
        assert_eq!(
            impossible.validate(),
            Err(
                constraint_solver_core::LnsExplorationPhaseValidationError::DecisionMismatch(
                    PhaseDecisionMismatchOperands.into(),
                )
            ),
        );
    }
}

#[test]
fn a_probe_that_cannot_be_snapshotted_keeps_root_and_resumes_ordinary_selection() {
    let mut problem = PhaseToy::new(10);
    problem.snapshot_focus = Some(10);
    let mut selector = RecordingBarrenSelector {
        sweep: Sweep::ContinuationUnavailable,
        stop_at: Some(0),
        ordinary: Vec::new(),
        feedback: Vec::new(),
    };
    let report = run_lns(&mut problem, &mut selector, &PhaseBackend, options())
        .expect("unsupported probe snapshot does not disturb the live root");
    assert_eq!(problem.focus, 10);
    assert_eq!(selector.ordinary, vec![0]);
    assert_eq!(report.stop_reason, StopReason::NoAcceptedMove);
    let [phase] = report.exploration_phases.as_slice() else {
        panic!("one phase observed");
    };
    assert_eq!(
        phase.decision,
        LnsExplorationPhaseDecision::NoRestorableAcceptedProbe
    );
    assert_eq!(phase.probes.len(), 1);
    assert_eq!(
        phase.probes[0].outcome,
        LnsExplorationProbeOutcome::Accepted
    );
    assert!(phase.selected_probe_index.is_none());
    assert_eq!(
        phase.probes[0]
            .final_fingerprint
            .as_ref()
            .map(StateFingerprint::as_str),
        Some("focus:8"),
        "the accepted probe retains its observed fingerprint without a snapshot",
    );
    assert_eq!(
        report.returned_state_origin,
        constraint_solver_core::LnsReturnedStateOrigin::RunStart,
    );
    phase
        .validate()
        .expect("phase retains the trial that could not be committed");
}
