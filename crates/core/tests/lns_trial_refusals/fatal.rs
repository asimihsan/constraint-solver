// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Refusal recovery never extends across corrupted rollback or nontrial seams.

use super::*;
use constraint_solver_core::{
    ArchiveObjectiveRestoreError, ExplorationObjectiveRestoreError, LnsExplorationConfig,
    LnsFinalStatePolicy, MultiLevelAcceptancePolicyConfig, ObjectiveObservationCaptureError,
    ObjectiveObservationValidationError, ObjectiveRestoreCaptureError, SelectedCommitCaptureError,
    TerminalObjectiveRestoreError,
};

#[test]
fn rollback_corruption_is_fatal_and_preserves_the_primary_refusal() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    problem.undo_offset = 1;
    let mut evaluator = RefusalEvaluator {
        refuse_values: vec![8],
        ..RefusalEvaluator::default()
    };
    let mut observer = RefusalObserver::default();
    let error = run_ordinary(
        &mut problem,
        &mut evaluator,
        vec![
            CandidateSpec::new("refused", 8, 0),
            CandidateSpec::new("unreached", 4, 1),
        ],
        &mut observer,
    )
    .expect_err("a corrupt rollback must stop before the next sibling");
    let LnsRunError::TrialRefusalRollback { refusal, source } = *error else {
        panic!("expected original refusal and rollback verification failure");
    };
    assert_eq!(source, ObjectiveRestoreCaptureError::ScoreMismatch);
    assert_eq!(
        serde_json::to_value(refusal).expect("refusal JSON"),
        serde_json::to_value(evidence_sink::Diagnostic::of((), &refusal_cause(8)))
            .expect("cause JSON")
    );
    assert_eq!(problem.focus, 11);
    assert_eq!(problem.applied_values, [8]);
    assert_eq!(problem.undo_values, [8]);
    assert!(!problem.score_observed_values().contains(&8));
    assert_eq!(evaluator.observed_values, [10, 8, 11]);
    assert!(
        !observer.lifecycle.iter().any(|event| matches!(
            event,
            LnsLifecycleEvent::TrialRolledBack(_) | LnsLifecycleEvent::AcceptedCommitted(_)
        )),
        "fatal unmeasured rollback must not publish a measured rollback or committed state"
    );
}

#[test]
fn rollback_capture_failure_retains_both_complete_typed_causes() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut evaluator = RefusalEvaluator {
        refuse_values: vec![8],
        fatal_calls: vec![3],
        ..RefusalEvaluator::default()
    };
    let error = run_ordinary(
        &mut problem,
        &mut evaluator,
        vec![CandidateSpec::new("refused", 8, 0)],
        &mut RefusalObserver::default(),
    )
    .expect_err("rollback capture defect remains fatal");
    let LnsRunError::TrialRefusalRollback {
        refusal,
        source:
            ObjectiveRestoreCaptureError::Capture {
                source: ObjectiveObservationCaptureError::TypedEvaluationFailed(verification),
            },
    } = *error
    else {
        panic!("expected primary and verification causes");
    };
    assert_eq!(
        serde_json::to_value(refusal).expect("refusal"),
        serde_json::to_value(evidence_sink::Diagnostic::of((), &refusal_cause(8))).expect("cause")
    );
    assert_eq!(
        serde_json::to_value(verification).expect("verification"),
        serde_json::to_value(evidence_sink::Diagnostic::of((), &refusal_cause(10))).expect("cause")
    );
    assert_eq!(problem.focus, 10);
    assert_eq!(problem.undo_values, [8]);
}

#[test]
fn undeclared_defects_and_malformed_measurements_remain_fatal_after_one_undo() {
    for malformed in [false, true] {
        let mut problem = MultiRepairProblem::new(10).with_fingerprints();
        let mut evaluator = if malformed {
            RefusalEvaluator {
                malformed_calls: vec![2],
                ..RefusalEvaluator::default()
            }
        } else {
            RefusalEvaluator {
                fatal_calls: vec![2],
                ..RefusalEvaluator::default()
            }
        };
        let error = run_ordinary(
            &mut problem,
            &mut evaluator,
            vec![
                CandidateSpec::new("defective", 8, 0),
                CandidateSpec::new("unreached", 4, 1),
            ],
            &mut RefusalObserver::default(),
        )
        .expect_err("only explicit trial refusals recover");
        if malformed {
            assert!(matches!(
                *error,
                LnsRunError::ObjectiveObservation(
                    ObjectiveObservationValidationError::ScoreMismatch
                )
            ));
        } else {
            assert!(matches!(
                *error,
                LnsRunError::ObjectiveCapture(
                    ObjectiveObservationCaptureError::TypedEvaluationFailed(_)
                )
            ));
        }
        assert_eq!(problem.focus, 10);
        assert_eq!(problem.applied_values, [8]);
        assert_eq!(problem.undo_values, [8]);
        assert_eq!(evaluator.observed_values, [10, 8]);
    }
}

#[test]
fn initial_refusal_is_fatal_before_any_trial_application() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut evaluator = RefusalEvaluator {
        refuse_calls: vec![1],
        ..RefusalEvaluator::default()
    };
    let error = run_ordinary(
        &mut problem,
        &mut evaluator,
        vec![CandidateSpec::new("unreached", 8, 0)],
        &mut RefusalObserver::default(),
    )
    .expect_err("initial state must be measured");
    assert!(matches!(
        *error,
        LnsRunError::ObjectiveCapture(ObjectiveObservationCaptureError::TrialRefused { .. })
    ));
    assert_eq!(problem.applied_values, Vec::<i64>::new());
    assert_eq!(problem.undo_values, Vec::<i64>::new());
}

#[test]
fn selected_reapplication_refusal_is_fatal_and_undoes_the_selected_application() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut evaluator = RefusalEvaluator {
        refuse_calls: vec![3],
        ..RefusalEvaluator::default()
    };
    let error = run_ordinary(
        &mut problem,
        &mut evaluator,
        vec![CandidateSpec::new("selected", 8, 0)],
        &mut RefusalObserver::default(),
    )
    .expect_err("a selected state cannot be installed without measurement");
    assert!(matches!(
        *error,
        LnsRunError::SelectedCommitCapture(SelectedCommitCaptureError::Capture {
            source: ObjectiveObservationCaptureError::TrialRefused { .. },
        })
    ));
    assert_eq!(problem.focus, 10);
    assert_eq!(problem.applied_values, [8, 8]);
    assert_eq!(problem.undo_values, [8, 8]);
}

#[test]
fn exploration_restore_refusal_is_fatal_after_compensating_the_prior_state() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut evaluator = RefusalEvaluator {
        refuse_calls: vec![2],
        ..RefusalEvaluator::default()
    };
    let error = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut NamedSelector::new(vec!["pool"]),
        &BatchBackend::new(vec![("pool", vec![CandidateSpec::new("unreached", 8, 0)])]),
        LnsOptions::synthetic(73, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_operator_repeat_attempts(1),
        ),
        objective_context("run:restore-refusal"),
        &mut evaluator,
        &mut RefusalObserver::default(),
    )
    .expect_err("restored state must be measured");
    assert!(matches!(
        error,
        LnsRunError::ExplorationObjectiveRestore(ExplorationObjectiveRestoreError {
            primary: ObjectiveRestoreCaptureError::Capture {
                source: ObjectiveObservationCaptureError::TrialRefused { .. }
            },
            compensation: None,
        })
    ));
    assert_eq!(problem.focus, 10);
    assert_eq!(problem.applied_values, Vec::<i64>::new());
    assert_eq!(evaluator.observed_values, [10, 10, 10]);
}

#[test]
fn archive_restore_refusal_is_fatal_after_compensation() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut evaluator = RefusalEvaluator {
        refuse_calls: vec![5],
        ..RefusalEvaluator::default()
    };
    let error = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut NamedSelector::new(vec!["pool", "pool"]),
        &BatchBackend::new(vec![("pool", vec![CandidateSpec::new("selected", 0, 10)])]),
        LnsOptions::synthetic(73, 2).with_archive(
            LnsArchiveOptions::elite(2).with_restart_after_non_improving_iterations(1),
        ),
        objective_context("run:archive-refusal"),
        &mut evaluator,
        &mut RefusalObserver::default(),
    )
    .expect_err("archive state must be measured");
    assert!(matches!(
        error,
        LnsRunError::ArchiveObjectiveRestore(ArchiveObjectiveRestoreError {
            primary: ObjectiveRestoreCaptureError::Capture {
                source: ObjectiveObservationCaptureError::TrialRefused { .. }
            },
            compensation: None,
        })
    ));
    assert_eq!(problem.focus, 0);
    assert_eq!(evaluator.observed_values.len(), 6);
}

#[test]
fn terminal_restore_refusal_is_fatal_after_compensation() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut evaluator = RefusalEvaluator {
        refuse_calls: vec![6],
        ..RefusalEvaluator::default()
    };
    let error = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut NamedSelector::new(vec!["best", "worse"]),
        &BatchBackend::new(vec![
            ("best", vec![CandidateSpec::new("best", 0, 10)]),
            ("worse", vec![CandidateSpec::new("worse", 5, 5)]),
        ]),
        LnsOptions::synthetic(73, 2)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_archive(LnsArchiveOptions::disabled())
            .with_final_state_policy(LnsFinalStatePolicy::RestoreBestKnown),
        objective_context("run:terminal-refusal"),
        &mut evaluator,
        &mut RefusalObserver::default(),
    )
    .expect_err("terminal best state must be measured");
    assert!(matches!(
        error,
        LnsRunError::TerminalObjectiveRestore(TerminalObjectiveRestoreError {
            primary: ObjectiveRestoreCaptureError::Capture {
                source: ObjectiveObservationCaptureError::TrialRefused { .. }
            },
            compensation: None,
        })
    ));
    assert_eq!(problem.focus, 5);
    assert_eq!(evaluator.observed_values.len(), 7);
}
