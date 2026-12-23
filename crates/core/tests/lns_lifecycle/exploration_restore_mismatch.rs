// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exploration restore mismatch and compensation lifecycle contracts.

#![expect(
    clippy::expect_used,
    reason = "static lifecycle fixtures fail loudly on unexpected run failures"
)]

use super::*;

#[test]
fn observer_reports_exploration_score_mismatch_then_compensation() {
    assert_mismatch_outcomes(
        MultiRepairProblem::new(10)
            .with_fingerprints()
            .with_restore_offsets(vec![1, 0]),
        LnsLifecycleRestoreOutcome::ScoreMismatch,
    );
}

#[test]
fn observer_reports_exploration_fingerprint_mismatch_then_compensation() {
    assert_mismatch_outcomes(
        MultiRepairProblem::new(10)
            .with_fingerprints()
            .with_restore_fingerprint_overrides(vec![Some("wrong-root"), None]),
        LnsLifecycleRestoreOutcome::FingerprintMismatch,
    );
}

#[test]
fn exploration_does_not_publish_a_stale_live_root() {
    for (offsets, score) in [(vec![1, 1], 5), (vec![0, 1, 1], 11)] {
        let mut problem = MultiRepairProblem::new(10)
            .with_fingerprints()
            .with_restore_offsets(offsets);
        let backend = BatchBackend::new(vec![(
            "explore",
            vec![CandidateSpec::new("candidate:explore", score, 0)],
        )]);
        let mut selector = NamedSelector::new(vec!["explore"]);
        let mut observer = RecordingObserver::default();
        let error = run_lns_with_observer(
            &mut problem,
            &mut selector,
            &backend,
            LnsOptions::synthetic(41, 1)
                .with_exploration(LnsExplorationConfig::disabled().with_startup_iterations(1)),
            &mut observer,
        )
        .expect_err("a compensation that restores the wrong state must fail");
        let constraint_solver_core::LnsRunError::ExplorationRootUnverified {
            expected_score,
            observed_score,
            expected_fingerprint,
            observed_fingerprint,
            ..
        } = error
        else {
            panic!("expected typed exploration recovery evidence");
        };
        assert_eq!(expected_score.score.values()[0], 10);
        assert_eq!(observed_score.score.values()[0], 11);
        assert_ne!(expected_fingerprint, observed_fingerprint);
        let compensation = observer.events.iter().rev().find_map(|event| match event {
            LnsLifecycleEvent::ExplorationRootRestore { outcome, .. } => Some(*outcome),
            LnsLifecycleEvent::TrialRolledBack(_)
            | LnsLifecycleEvent::AcceptedCommitted(_)
            | LnsLifecycleEvent::SearchableArchiveRestore { .. }
            | LnsLifecycleEvent::TerminalFinalRestore { .. } => None,
        });
        assert_eq!(
            compensation,
            Some(LnsLifecycleRestoreOutcome::ScoreMismatch)
        );
    }
}

#[test]
fn observer_does_not_certify_same_score_compensation_with_wrong_identity() {
    let mut problem = MultiRepairProblem::new(10)
        .with_fingerprints()
        .with_restore_fingerprint_overrides(vec![Some("wrong-root"), Some("wrong-compensation")]);
    let backend = BatchBackend::new(vec![(
        "explore",
        vec![CandidateSpec::new("candidate:explore", 5, 0)],
    )]);
    let mut observer = RecordingObserver::default();
    let result = run_lns_with_observer(
        &mut problem,
        &mut NamedSelector::new(vec!["explore"]),
        &backend,
        LnsOptions::synthetic(41, 1)
            .with_exploration(LnsExplorationConfig::disabled().with_startup_iterations(1)),
        &mut observer,
    );
    assert!(matches!(
        result,
        Err(constraint_solver_core::LnsRunError::ExplorationRootUnverified { .. })
    ));
    let outcomes = observer
        .events
        .iter()
        .filter_map(|event| match event {
            LnsLifecycleEvent::ExplorationRootRestore { outcome, .. } => Some(*outcome),
            LnsLifecycleEvent::TrialRolledBack(_)
            | LnsLifecycleEvent::AcceptedCommitted(_)
            | LnsLifecycleEvent::SearchableArchiveRestore { .. }
            | LnsLifecycleEvent::TerminalFinalRestore { .. } => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        outcomes,
        [LnsLifecycleRestoreOutcome::FingerprintMismatch; 2]
    );
}

fn assert_mismatch_outcomes(mut problem: MultiRepairProblem, expected: LnsLifecycleRestoreOutcome) {
    let backend = BatchBackend::new(vec![(
        "explore",
        vec![CandidateSpec::new("candidate:explore", 5, 0)],
    )]);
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
    .expect("LNS run should preserve compensated live state");

    assert_eq!(
        report.returned_score.score.values()[0],
        10,
        "compensation must restore the pre-attempt live score"
    );
    let outcomes = observer
        .events
        .iter()
        .filter_map(|event| match event {
            LnsLifecycleEvent::ExplorationRootRestore { outcome, .. } => Some(*outcome),
            LnsLifecycleEvent::TrialRolledBack(_)
            | LnsLifecycleEvent::AcceptedCommitted(_)
            | LnsLifecycleEvent::SearchableArchiveRestore { .. }
            | LnsLifecycleEvent::TerminalFinalRestore { .. } => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        outcomes,
        vec![
            expected,
            LnsLifecycleRestoreOutcome::CompensatedPreviousState,
        ],
        "mismatch evidence must precede successful compensation"
    );
    let identities = observer
        .events
        .iter()
        .filter_map(|event| match event {
            LnsLifecycleEvent::ExplorationRootRestore { identity, .. } => {
                identity.exploration_restore.as_ref()
            }
            LnsLifecycleEvent::TrialRolledBack(_)
            | LnsLifecycleEvent::AcceptedCommitted(_)
            | LnsLifecycleEvent::SearchableArchiveRestore { .. }
            | LnsLifecycleEvent::TerminalFinalRestore { .. } => None,
        })
        .collect::<Vec<_>>();
    assert!(
        identities.iter().all(|identity| {
            identity.phase_kind == constraint_solver_core::LnsExplorationPhaseKind::Startup
                && identity.phase_instance_ordinal == 0
                && identity.trajectory_ordinal == Some(0)
                && identity
                    .requested_fingerprint
                    .as_ref()
                    .is_some_and(|fp| fp.as_str() == "focus:10")
                && identity.requested_score.score.values()[0] == 10
        }),
        "restore and compensation must retain the exact requested phase/probe state"
    );
}

#[test]
fn faulty_trajectory_compensation_returns_the_score_only_root_refusal() {
    let mut problem = MultiRepairProblem::new(10)
        .with_fingerprints()
        .with_restore_fingerprint_overrides(vec![None, Some("wrong-selected"), Some("wrong-root")]);
    let backend = BatchBackend::new(vec![(
        "explore",
        vec![CandidateSpec::new("candidate:explore", 5, 0)],
    )]);
    let result = run_lns_with_observer(
        &mut problem,
        &mut NamedSelector::new(vec!["explore"]),
        &backend,
        LnsOptions::synthetic(41, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_max_sequence_depth(1)
                .with_operator_repeat_attempts(1),
        ),
        &mut RecordingObserver::default(),
    );
    let Err(constraint_solver_core::LnsRunError::ExplorationRootUnverified {
        expected_score,
        observed_score,
        expected_fingerprint,
        observed_fingerprint,
        ..
    }) = result
    else {
        panic!("failed score-only compensation must retain actual root identity");
    };
    assert_eq!(expected_score, observed_score);
    assert_eq!(
        expected_fingerprint
            .as_ref()
            .map(constraint_solver_core::StateFingerprint::as_str),
        Some("focus:10")
    );
    assert_eq!(
        observed_fingerprint
            .as_ref()
            .map(constraint_solver_core::StateFingerprint::as_str),
        Some("wrong-root")
    );
}
