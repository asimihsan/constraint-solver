// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Evidence boundaries under actual archive and terminal restoration.

use super::*;
use std::rc::Rc;

#[test]
fn observer_reports_terminal_best_state_restore() {
    let backend = BatchBackend::new(vec![
        ("best", vec![CandidateSpec::new("candidate:best", 5, 0)]),
        (
            "late-worse",
            vec![CandidateSpec::new("candidate:late-worse", 6, 0)],
        ),
    ]);
    let progress = ProgressLog::default();
    let mut problem = MultiRepairProblem::new(10)
        .with_fingerprints()
        .with_progress(Rc::clone(&progress));
    let mut selector =
        NamedSelector::new(vec!["best", "late-worse"]).with_progress(Rc::clone(&progress));
    let mut observer = RecordingObserver {
        progress: Some(Rc::clone(&progress)),
        ..RecordingObserver::default()
    };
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
        LnsFinalStateOutcome::RestoredBestKnown
    );
    assert_eq!(report.best_score.score.values()[0], 5);
    assert!(
        matches!(
            progress.borrow().as_slice(),
            [
                ProgressEvent::Feedback(0),
                ProgressEvent::Completed {
                    iteration: 0,
                    live_focus: 5,
                    ..
                },
                ProgressEvent::Feedback(1),
                ProgressEvent::Completed {
                    iteration: 1,
                    live_focus: 6,
                    ..
                },
                ProgressEvent::SearchEnded {
                    completed: 2,
                    live_focus: 6,
                    ..
                },
                ProgressEvent::TerminalRestored(5),
            ]
        ),
        "observer must see feedback and ending before terminal restoration"
    );

    let best = report.best_origin.as_ref().expect("best proposal origin");
    assert_eq!(
        report.returned_state_origin,
        constraint_solver_core::LnsReturnedStateOrigin::Proposal {
            occurrence: constraint_solver_core::LnsProposalOccurrenceIdentity::from(best),
        }
    );
    assert!(observer.events.iter().any(|event| {
        matches!(
            event,
            LnsLifecycleEvent::TerminalFinalRestore { outcome, .. }
                if *outcome == constraint_solver_core::LnsLifecycleRestoreOutcome::Restored
        )
    }));
}

#[test]
fn observer_reports_archive_score_mismatch_when_compensation_also_misses() {
    let backend = BatchBackend::new(vec![
        ("best", vec![CandidateSpec::new("candidate:best", 5, 0)]),
        (
            "late-worse",
            vec![CandidateSpec::new("candidate:late", 6, 0)],
        ),
        (
            "after-compensation",
            vec![CandidateSpec::new("candidate:after", 4, 0)],
        ),
        (
            "after-observation",
            vec![CandidateSpec::new("candidate:last", 3, 0)],
        ),
    ]);
    let progress = ProgressLog::default();
    let mut problem = MultiRepairProblem::new(10)
        .with_fingerprints()
        .with_progress(Rc::clone(&progress));
    problem.restore_offset = 1;
    let mut selector = NamedSelector::new(vec![
        "best",
        "late-worse",
        "after-compensation",
        "after-observation",
    ]);
    let mut observer = RecordingObserver::default();
    let report = run_lns_with_observer(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(41, 4)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_archive(
                LnsArchiveOptions::elite(4).with_restart_after_non_improving_iterations(1),
            ),
        &mut observer,
    )
    .expect("LNS run should succeed");
    let outcomes = observer
        .events
        .iter()
        .filter_map(|event| match event {
            LnsLifecycleEvent::SearchableArchiveRestore { outcome, .. } => Some(*outcome),
            LnsLifecycleEvent::TrialRolledBack(_)
            | LnsLifecycleEvent::AcceptedCommitted(_)
            | LnsLifecycleEvent::ExplorationRootRestore { .. }
            | LnsLifecycleEvent::TerminalFinalRestore { .. } => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        outcomes,
        vec![
            LnsLifecycleRestoreOutcome::ScoreMismatch,
            LnsLifecycleRestoreOutcome::ScoreMismatch
        ]
    );
    assert!(
        progress.borrow().iter().any(|event| matches!(
            event,
            ProgressEvent::Completed {
                iteration: 1,
                live_focus: 7,
                reported_score: 7,
                origin: constraint_solver_core::LnsReturnedStateOrigin::UnverifiedArchiveRecovery {
                    iteration: 1
                },
            }
        )),
        "the live residue must not inherit the previous proposal's origin"
    );
    assert_eq!(report.iterations.len(), 2);
    assert_eq!(
        report.stop_reason,
        constraint_solver_core::StopReason::BackendUnavailable
    );
    assert_eq!(report.latest_accepted_score.score.values()[0], 6);
    assert_eq!(report.returned_score.score.values()[0], 7);
}

#[test]
fn rejected_archive_compensation_reports_the_mutated_live_score() {
    use constraint_solver_core::{
        LnsDecisionEvidenceContext, StopReason, run_lns_with_decision_evidence,
    };

    let backend = BatchBackend::new(vec![
        ("best", vec![CandidateSpec::new("candidate:best", 5, 0)]),
        ("late", vec![CandidateSpec::new("candidate:late", 6, 0)]),
    ]);
    let progress = ProgressLog::default();
    let mut problem = MultiRepairProblem::new(10)
        .with_fingerprints()
        .with_restore_steps([
            Ok(2),
            Err(constraint_solver_core::LnsStateRestoreError::Rejected),
        ])
        .with_progress(Rc::clone(&progress));
    let mut selector = NamedSelector::new(vec!["best", "late"]);
    let mut observer = RecordingObserver::default();
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(41, 4)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_archive(
                LnsArchiveOptions::elite(4).with_restart_after_non_improving_iterations(1),
            )
            .with_final_state_policy(LnsFinalStatePolicy::RestoreBestKnown),
        LnsDecisionEvidenceContext::new("run:archive-residue", "config:archive-residue")
            .expect("decision evidence context"),
        &mut observer,
    )
    .expect("the decision stream retains the actual score and unknown origin");

    assert_eq!(
        report.iterations.len(),
        2,
        "residue cannot become a search source"
    );
    assert_eq!(report.stop_reason, StopReason::BackendUnavailable);
    assert_eq!(report.latest_accepted_score.score.values()[0], 6);
    assert_eq!(report.returned_score.score.values()[0], 7);
    assert_eq!(
        report.final_state.outcome,
        LnsFinalStateOutcome::UnverifiedArchiveRecovery
    );
    assert_archive_residue_stream(report.decision_stream.expect("complete decision evidence"));

    assert!(matches!(
        progress.borrow().get(1..),
        Some([
            ProgressEvent::Completed {
                iteration: 1,
                live_focus: 7,
                reported_score: 7,
                ..
            },
            ProgressEvent::SearchEnded {
                completed: 2,
                live_focus: 7,
                reported_score: 7,
                ..
            }
        ])
    ));
    assert!(observer.events.iter().any(|event| matches!(
        event,
        LnsLifecycleEvent::SearchableArchiveRestore {
            outcome: LnsLifecycleRestoreOutcome::Rejected,
            ..
        }
    )));
}

#[expect(
    clippy::expect_used,
    reason = "the fixture requires a complete canonical stream"
)]
fn assert_archive_residue_stream(mut stream: constraint_solver_core::LnsDecisionStream) {
    use constraint_solver_core::{LnsDecisionEvent, TerminalReturnedStateSource};

    stream
        .validate()
        .expect("the actual stream closes on archive residue");
    for corrupt in [true, false] {
        let mut forged = stream.clone();
        let completion = forged
            .events
            .iter_mut()
            .rev()
            .find_map(|event| {
                if let LnsDecisionEvent::ArchiveAction(record) = event
                    && record.action.kind
                        == constraint_solver_core::LnsArchiveEventKind::RestoreCompleted
                {
                    Some(record)
                } else {
                    None
                }
            })
            .expect("archive completion before the terminal residue");
        if corrupt {
            completion.action.restore_outcome =
                Some(constraint_solver_core::LnsArchiveRestoreOutcome::Restored);
        } else {
            completion.action.iteration = completion.action.iteration.saturating_add(1);
        }
        assert!(
            matches!(
                forged.validate(),
                Err(constraint_solver_core::LnsDecisionStreamError::InvalidRestoreAdvancement),
            ),
            "archive closure rejects mismatches in both outcome and iteration"
        );
    }
    let terminal = stream
        .events
        .last_mut()
        .and_then(|event| {
            if let LnsDecisionEvent::TerminalReturnedStateTransition(record) = event {
                Some(record)
            } else {
                None
            }
        })
        .expect("terminal closure after unresolved archive restore");
    assert_eq!(
        terminal.source,
        TerminalReturnedStateSource::FailedRestoreResidue,
        "the final state was not recovered"
    );
    assert_eq!(
        terminal.returned_score.score.values()[0],
        7,
        "the terminal observes the state left by failed compensation"
    );
    assert!(
        terminal.requested_restore_outcome.is_none(),
        "residue must not trigger another terminal restore"
    );
    terminal.source = TerminalReturnedStateSource::LastAccepted;
    assert!(
        matches!(
            stream.validate(),
            Err(constraint_solver_core::LnsDecisionStreamError::InvalidTerminalClosure)
        ),
        "residue cannot be claimed as the last accepted state"
    );
}
