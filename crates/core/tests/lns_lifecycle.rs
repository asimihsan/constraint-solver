// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Contract tests for authoritative LNS lifecycle observation.

use constraint_solver_core::{
    LnsArchiveOptions, LnsExplorationConfig, LnsFinalStateOutcome, LnsFinalStatePolicy,
    LnsLifecycleEvent, LnsLifecycleObserver, LnsLifecycleRestoreOutcome, LnsOptions,
    LnsRestoreScore, MultiLevelAcceptancePolicyConfig, run_lns, run_lns_with_observer,
};

#[path = "lns_lifecycle/exploration_restore_mismatch.rs"]
mod exploration_restore_mismatch;
#[expect(
    dead_code,
    reason = "shared multi-repair support imports its focused test-memory helpers"
)]
#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;
#[path = "lns_lifecycle/search_observation.rs"]
mod search_observation;

use lns_multi_repair_support::{
    BatchBackend, CandidateSpec, MultiRepairProblem, NamedSelector, ProgressEvent, ProgressLog,
};

#[derive(Default)]
struct RecordingObserver {
    events: Vec<LnsLifecycleEvent>,
    archive_events: Vec<constraint_solver_core::LnsArchiveEvent>,
    progress: Option<ProgressLog>,
}

impl LnsLifecycleObserver for RecordingObserver {
    fn wants_lifecycle_events(&self) -> bool {
        true
    }

    fn on_archive_decision(&mut self, event: &constraint_solver_core::LnsArchiveEvent) {
        self.archive_events.push(event.clone());
    }

    fn on_lifecycle_event(&mut self, event: &LnsLifecycleEvent) {
        if let (
            Some(log),
            LnsLifecycleEvent::TerminalFinalRestore {
                identity,
                outcome: LnsLifecycleRestoreOutcome::Restored,
                ..
            },
        ) = (&self.progress, event)
            && let LnsRestoreScore::Observed(observed) = &identity.post_score
            && let Some(&score) = observed.score.values().first()
        {
            log.borrow_mut()
                .push(ProgressEvent::TerminalRestored(score));
        }
        self.events.push(event.clone());
    }
}

#[test]
fn observer_distinguishes_trial_rollback_from_committed_acceptance_and_is_inert() {
    let backend = BatchBackend::new(vec![
        (
            "reject",
            vec![CandidateSpec::new("candidate:rejected", 20, 0)],
        ),
        (
            "accept",
            vec![CandidateSpec::new("candidate:accepted", 0, 0)],
        ),
    ]);

    let mut observed_problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut observed_selector = NamedSelector::new(vec!["reject", "accept"]);
    let mut observer = RecordingObserver::default();
    let observed = run_lns_with_observer(
        &mut observed_problem,
        &mut observed_selector,
        &backend,
        LnsOptions::synthetic(41, 2),
        &mut observer,
    );

    let mut plain_problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut plain_selector = NamedSelector::new(vec!["reject", "accept"]);
    let plain = run_lns(
        &mut plain_problem,
        &mut plain_selector,
        &backend,
        LnsOptions::synthetic(41, 2),
    );

    assert_eq!(observed, plain);
    assert_eq!(observed_problem.focus, plain_problem.focus);
    assert_eq!(
        observer
            .events
            .iter()
            .filter(|event| matches!(event, LnsLifecycleEvent::TrialRolledBack(_)))
            .count(),
        2,
        "both evaluated candidates must be rolled back before acceptance commits"
    );
    let committed = observer
        .events
        .iter()
        .filter_map(|event| match event {
            LnsLifecycleEvent::AcceptedCommitted(identity) => Some(identity),
            LnsLifecycleEvent::TrialRolledBack(_)
            | LnsLifecycleEvent::ExplorationRootRestore { .. }
            | LnsLifecycleEvent::SearchableArchiveRestore { .. }
            | LnsLifecycleEvent::TerminalFinalRestore { .. } => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(committed.len(), 1);
    assert_eq!(
        committed[0]
            .candidate_id
            .as_ref()
            .map(constraint_solver_core::RepairCandidateId::as_str),
        Some("candidate:accepted")
    );
    assert!(matches!(
        observer.events.as_slice(),
        [
            LnsLifecycleEvent::TrialRolledBack(rejected),
            LnsLifecycleEvent::TrialRolledBack(accepted_trial),
            LnsLifecycleEvent::AcceptedCommitted(accepted_commit),
        ] if rejected.candidate_id.as_ref().map(constraint_solver_core::RepairCandidateId::as_str) == Some("candidate:rejected")
            && rejected.pre_score.score.values()[0] == 20
            && rejected.post_score.score.values()[0] == 10
            && rejected.pre_fingerprint.as_ref().map(constraint_solver_core::StateFingerprint::as_str) == Some("focus:20")
            && rejected.post_fingerprint.as_ref().map(constraint_solver_core::StateFingerprint::as_str) == Some("focus:10")
            && accepted_trial.candidate_id.as_ref().map(constraint_solver_core::RepairCandidateId::as_str) == Some("candidate:accepted")
            && accepted_commit.candidate_id.as_ref().map(constraint_solver_core::RepairCandidateId::as_str) == Some("candidate:accepted")
            && accepted_commit.pre_score.score.values()[0] == 10
            && accepted_commit.post_score.score.values()[0] == 0
    ));
}

#[test]
fn observer_reports_terminal_restore_failure_and_failed_compensation_in_order() {
    let backend = BatchBackend::new(vec![
        ("best", vec![CandidateSpec::new("candidate:best", 5, 0)]),
        (
            "late-worse",
            vec![CandidateSpec::new("candidate:late-worse", 6, 0)],
        ),
    ]);
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    problem.restore_error = Some(constraint_solver_core::LnsStateRestoreError::Rejected);
    let mut selector = NamedSelector::new(vec!["best", "late-worse"]);
    let mut observer = RecordingObserver::default();
    let report = run_lns_with_observer(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(41, 2)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_final_state_policy(LnsFinalStatePolicy::RestoreBestKnown),
        &mut observer,
    )
    .expect("LNS run should succeed");

    assert_eq!(
        report.final_state.outcome,
        LnsFinalStateOutcome::RestoreRejected
    );
    let terminal_outcomes = observer
        .events
        .iter()
        .filter_map(|event| match event {
            LnsLifecycleEvent::TerminalFinalRestore { outcome, .. } => Some(*outcome),
            LnsLifecycleEvent::TrialRolledBack(_)
            | LnsLifecycleEvent::AcceptedCommitted(_)
            | LnsLifecycleEvent::ExplorationRootRestore { .. }
            | LnsLifecycleEvent::SearchableArchiveRestore { .. } => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        terminal_outcomes,
        vec![
            LnsLifecycleRestoreOutcome::Rejected,
            LnsLifecycleRestoreOutcome::Rejected,
        ]
    );
}

#[test]
fn invalid_plain_restore_closes_both_attempts_before_reporting_the_score_error() {
    use constraint_solver_core::{
        EvaluationStatus, LnsArchiveEventKind, LnsArchiveRestoreOutcome, LnsRunError, LnsScoreRole,
        LnsScoreStateError,
    };
    for (archive, invalid_focus, offsets, expected_role) in [
        (true, 7, [2, 0], LnsScoreRole::Restored),
        (false, 7, [2, 0], LnsScoreRole::Restored),
        (false, 8, [2, 2], LnsScoreRole::Current),
    ] {
        let backend = BatchBackend::new(vec![
            ("best", vec![CandidateSpec::new("candidate:best", 5, 0)]),
            (
                "late-worse",
                vec![CandidateSpec::new("candidate:late-worse", 6, 0)],
            ),
        ]);
        let mut selector = NamedSelector::new(vec!["best", "late-worse"]);
        let mut problem = MultiRepairProblem::new(10).with_fingerprints();
        problem.restore_offsets = offsets.to_vec();
        problem.invalid_score_at = Some(invalid_focus);
        let base_options =
            LnsOptions::synthetic(41, 2).with_acceptance(MultiLevelAcceptancePolicyConfig::late(2));
        let options = if archive {
            base_options.with_archive(
                LnsArchiveOptions::elite(4).with_restart_after_non_improving_iterations(1),
            )
        } else {
            base_options.with_final_state_policy(LnsFinalStatePolicy::RestoreBestKnown)
        };
        let mut observer = RecordingObserver::default();
        let error = run_lns_with_observer(
            &mut problem,
            &mut selector,
            &backend,
            options,
            &mut observer,
        )
        .expect_err("invalid restored score must fail the run");
        assert!(matches!(
            error,
            LnsRunError::Score(LnsScoreStateError::InvalidStatus {
                role, actual: EvaluationStatus::ModelInfeasible,
            }) if role == expected_role
        ));
        let restores = observer
            .events
            .iter()
            .filter_map(|event| match event {
                LnsLifecycleEvent::SearchableArchiveRestore {
                    identity, outcome, ..
                } if archive => Some((identity, *outcome)),
                LnsLifecycleEvent::TerminalFinalRestore {
                    identity, outcome, ..
                } if !archive => Some((identity, *outcome)),
                LnsLifecycleEvent::TrialRolledBack(_)
                | LnsLifecycleEvent::AcceptedCommitted(_)
                | LnsLifecycleEvent::ExplorationRootRestore { .. }
                | LnsLifecycleEvent::SearchableArchiveRestore { .. }
                | LnsLifecycleEvent::TerminalFinalRestore { .. } => None,
            })
            .collect::<Vec<_>>();
        let [(requested, primary), (compensation, recovery)] = restores.as_slice() else {
            panic!("invalid score must still produce restore and compensation observations");
        };
        assert_eq!(*primary, LnsLifecycleRestoreOutcome::ScoreMismatch);
        assert_eq!(requested.post_score, compensation.pre_score);
        let LnsRestoreScore::Observed(recovered) = &compensation.post_score else {
            panic!("the domain supplied an actual post-compensation score");
        };
        assert_eq!(
            recovered.score.values().first().copied(),
            Some(problem.focus)
        );
        if expected_role == LnsScoreRole::Current {
            assert_eq!(*recovery, LnsLifecycleRestoreOutcome::ScoreMismatch);
            assert_eq!(recovered.status, EvaluationStatus::ModelInfeasible);
        } else {
            assert_eq!(
                *recovery,
                LnsLifecycleRestoreOutcome::CompensatedLatestAccepted
            );
            assert_eq!(problem.focus, 6);
        }
        if archive {
            assert!(observer.archive_events.iter().any(|event| {
                event.kind == LnsArchiveEventKind::RestoreCompleted
                    && event.restore_outcome
                        == Some(LnsArchiveRestoreOutcome::RestoredModelInfeasible)
            }));
        }
    }
}

#[test]
fn observer_reports_searchable_archive_restore() {
    let backend = BatchBackend::new(vec![
        ("best", vec![CandidateSpec::new("candidate:best", 5, 0)]),
        (
            "late-worse",
            vec![CandidateSpec::new("candidate:late-worse", 6, 0)],
        ),
    ]);
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["best", "late-worse"]);
    let mut observer = RecordingObserver::default();
    let report = run_lns_with_observer(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(41, 2)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_archive(
                LnsArchiveOptions::elite(4).with_restart_after_non_improving_iterations(1),
            ),
        &mut observer,
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus, 5);
    assert!(
        report.iterations[1]
            .archive_events
            .iter()
            .any(|event| event.restore_outcome.is_some())
    );
    assert!(observer.events.iter().any(|event| {
        matches!(
            event,
            LnsLifecycleEvent::SearchableArchiveRestore { outcome, .. }
                if *outcome == LnsLifecycleRestoreOutcome::Restored
        )
    }));
}

#[test]
fn observer_reports_archive_restore_rejection_and_source() {
    let backend = BatchBackend::new(vec![
        ("best", vec![CandidateSpec::new("candidate:best", 5, 0)]),
        (
            "late-worse",
            vec![CandidateSpec::new("candidate:late-worse", 6, 0)],
        ),
    ]);
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    problem.restore_error = Some(constraint_solver_core::LnsStateRestoreError::Rejected);
    let mut selector = NamedSelector::new(vec!["best", "late-worse"]);
    let mut observer = RecordingObserver::default();
    let _report = run_lns_with_observer(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(41, 2)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_archive(
                LnsArchiveOptions::elite(4).with_restart_after_non_improving_iterations(1),
            ),
        &mut observer,
    )
    .expect("LNS run should succeed");

    let restores = observer
        .events
        .iter()
        .filter_map(|event| match event {
            LnsLifecycleEvent::SearchableArchiveRestore {
                source, outcome, ..
            } => Some((source, *outcome)),
            LnsLifecycleEvent::TrialRolledBack(_)
            | LnsLifecycleEvent::AcceptedCommitted(_)
            | LnsLifecycleEvent::ExplorationRootRestore { .. }
            | LnsLifecycleEvent::TerminalFinalRestore { .. } => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(restores.len(), 2);
    assert_eq!(restores[0].1, LnsLifecycleRestoreOutcome::Rejected);
    assert_eq!(restores[1].1, LnsLifecycleRestoreOutcome::Rejected);
    assert!(matches!(
        restores[0].0,
        constraint_solver_core::LnsLifecycleRestoreSource::Archive { .. }
    ));
}

#[test]
fn observer_reports_exploration_root_restores() {
    let backend = BatchBackend::new(vec![(
        "explore",
        vec![CandidateSpec::new("candidate:explore", 5, 0)],
    )]);
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["explore"]);
    let mut observer = RecordingObserver::default();
    let report = run_lns_with_observer(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(41, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_operator_repeat_attempts(1),
        ),
        &mut observer,
    )
    .expect("LNS run should succeed");

    assert_ne!(
        report.exploration_phases,
        Vec::<constraint_solver_core::LnsExplorationPhaseReport>::new()
    );
    assert!(observer.events.iter().any(|event| {
        matches!(
            event,
            LnsLifecycleEvent::ExplorationRootRestore { outcome, .. }
                if *outcome == LnsLifecycleRestoreOutcome::Restored
        )
    }));
}

#[test]
fn observer_reports_exploration_root_restore_rejection() {
    let backend = BatchBackend::new(vec![(
        "explore",
        vec![CandidateSpec::new("candidate:explore", 5, 0)],
    )]);
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    problem.restore_error = Some(constraint_solver_core::LnsStateRestoreError::Rejected);
    let mut selector = NamedSelector::new(vec!["explore"]);
    let mut observer = RecordingObserver::default();
    let report = run_lns_with_observer(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(41, 1)
            .with_exploration(LnsExplorationConfig::disabled().with_startup_iterations(1)),
        &mut observer,
    )
    .expect("LNS run should succeed");

    let phase = report
        .exploration_phases
        .first()
        .expect("restore rejection should produce an exploration phase");
    assert_eq!(
        phase.decision,
        constraint_solver_core::LnsExplorationPhaseDecision::RestoreFailed
    );
    assert_eq!(
        phase.probes,
        Vec::<constraint_solver_core::LnsExplorationProbeReport>::new()
    );
    phase
        .validate()
        .expect("producer zero-probe restore-failure report should validate");
    assert!(observer.events.iter().any(|event| {
        matches!(
            event,
            LnsLifecycleEvent::ExplorationRootRestore { outcome, .. }
                if *outcome == LnsLifecycleRestoreOutcome::Rejected
        )
    }));
}
