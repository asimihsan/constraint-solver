// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Objective-pair authority at complete-state archive restart seams.

use super::*;
use crate::capacity_contracts::{ScriptedEvaluator, objective_context, objective_score};
use constraint_solver_core::{
    ArchiveObjectiveRestoreError, LnsArchiveOptions, LnsRestoreScore, LnsRunError,
    ObjectiveRestoreCaptureError, lns::run_lns_with_decision_and_objective_evidence,
};

const fn archive_options() -> LnsOptions {
    LnsOptions::synthetic(17, 2)
        .with_archive(LnsArchiveOptions::elite(2).with_restart_after_non_improving_iterations(1))
}

fn archive_fixture() -> (MultiRepairProblem, NamedSelector, BatchBackend) {
    (
        MultiRepairProblem::new(10).with_fingerprints(),
        NamedSelector::new(vec!["pool", "pool"]),
        BatchBackend::new(vec![(
            "pool",
            vec![CandidateSpec::new("candidate:selected", 0, 10)],
        )]),
    )
}

#[test]
fn objective_archive_restore_validates_the_stored_pair_once() {
    let (mut problem, mut selector, backend) = archive_fixture();
    let mut evaluator = ScriptedEvaluator::valid();
    let mut observer = RecordingObserver::default();
    let report = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        archive_options(),
        objective_context("run:objective-archive-valid"),
        &mut evaluator,
        &mut observer,
    )
    .expect("objective archive restart");

    assert_eq!(problem.focus, 0);
    assert_eq!(report.returned_score, objective_score(0));
    assert_eq!(evaluator.calls, 5, "run, trial, commit, trial, restore");
    assert!(
        observer
            .events()
            .iter()
            .any(|event| matches!(event, LnsLifecycleEvent::SearchableArchiveRestore { .. }))
    );
}

#[test]
fn objective_archive_mismatch_compensates_and_reports_both_seams() {
    let (mut problem, mut selector, backend) = archive_fixture();
    problem.restore_offsets = vec![1, 0];
    let mut evaluator = ScriptedEvaluator::valid();
    let mut observer = RecordingObserver::default();
    let error = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        archive_options(),
        objective_context("run:objective-archive-mismatch"),
        &mut evaluator,
        &mut observer,
    )
    .expect_err("archive pair mismatch must terminate after compensation");

    assert_eq!(
        error,
        LnsRunError::ArchiveObjectiveRestore(ArchiveObjectiveRestoreError {
            primary: ObjectiveRestoreCaptureError::ScoreMismatch,
            compensation: None,
        })
    );
    assert_eq!(problem.focus, 0);
    assert_eq!(
        evaluator.calls, 6,
        "failed restore and compensation each capture once"
    );
    let observed = observer
        .events()
        .iter()
        .filter_map(|event| {
            if let LnsLifecycleEvent::SearchableArchiveRestore { identity, .. } = event {
                Some((&identity.pre_score, &identity.post_score))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(
        observed,
        [
            (
                &LnsRestoreScore::Observed(objective_score(0)),
                &LnsRestoreScore::Observed(objective_score(1))
            ),
            (
                &LnsRestoreScore::Observed(objective_score(1)),
                &LnsRestoreScore::Observed(objective_score(0))
            ),
        ]
    );
}

#[test]
fn objective_archive_capture_failure_compensates_once() {
    let (mut problem, mut selector, backend) = archive_fixture();
    let mut evaluator = ScriptedEvaluator::failing_at(5);
    let mut observer = RecordingObserver::default();
    let error = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        archive_options(),
        objective_context("run:objective-archive-capture-failure"),
        &mut evaluator,
        &mut observer,
    )
    .expect_err("archive capture failure must compensate");

    assert!(matches!(
        error,
        LnsRunError::ArchiveObjectiveRestore(ArchiveObjectiveRestoreError {
            primary: ObjectiveRestoreCaptureError::Capture { .. },
            compensation: None,
        })
    ));
    assert_eq!(problem.focus, 0);
    assert_eq!(evaluator.calls, 6);
    let observed = observer
        .events()
        .iter()
        .filter_map(|event| {
            if let LnsLifecycleEvent::SearchableArchiveRestore { identity, .. } = event {
                Some((&identity.pre_score, &identity.post_score))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let [
        (initial, missing_after_restore),
        (missing_before_compensation, recovered),
    ] = observed.as_slice()
    else {
        panic!("failed capture and compensation must both be observed");
    };
    assert_eq!(**initial, LnsRestoreScore::Observed(objective_score(0)));
    assert!(matches!(
        missing_after_restore,
        LnsRestoreScore::Unavailable(cause) if matches!(cause.as_ref(), ObjectiveRestoreCaptureError::Capture { .. })
    ));
    assert_eq!(missing_before_compensation, missing_after_restore);
    assert_eq!(**recovered, LnsRestoreScore::Observed(objective_score(0)));
}

#[test]
fn objective_archive_preserves_primary_and_compensation_capture_failures() {
    let (mut problem, mut selector, backend) = archive_fixture();
    problem.restore_offsets = vec![1, 0];
    let mut evaluator = ScriptedEvaluator::failing_at(6);
    let error = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        archive_options(),
        objective_context("run:objective-archive-compensation-failure"),
        &mut evaluator,
        &mut RecordingObserver::default(),
    )
    .expect_err("compensation capture failure must remain attached");

    assert!(matches!(
        error,
        LnsRunError::ArchiveObjectiveRestore(ArchiveObjectiveRestoreError {
            primary: ObjectiveRestoreCaptureError::ScoreMismatch,
            compensation: Some(ObjectiveRestoreCaptureError::Capture { .. }),
        })
    ));
    assert_eq!(problem.focus, 0);
    assert_eq!(evaluator.calls, 6);
}

#[test]
fn objective_archive_restore_checks_identity_with_equal_score_and_ledger() {
    for (override_after_compensation, expected_compensation) in [
        (None, None),
        (
            Some("wrong-compensation"),
            Some(ObjectiveRestoreCaptureError::FingerprintMismatch),
        ),
    ] {
        let (mut problem, mut selector, backend) = archive_fixture();
        problem.restore_fingerprint_overrides =
            vec![Some("wrong-state"), override_after_compensation];
        let mut evaluator = ScriptedEvaluator::valid();
        let mut observer = RecordingObserver::default();
        let error = run_lns_with_decision_and_objective_evidence(
            &mut problem,
            &mut selector,
            &backend,
            archive_options(),
            objective_context("run:objective-archive-identity"),
            &mut evaluator,
            &mut observer,
        )
        .expect_err("archive identity mismatch must fail even at identical score");
        assert_eq!(problem.focus, 0);
        assert_eq!(evaluator.calls, 6);
        assert_eq!(
            error,
            LnsRunError::ArchiveObjectiveRestore(ArchiveObjectiveRestoreError {
                primary: ObjectiveRestoreCaptureError::FingerprintMismatch,
                compensation: expected_compensation,
            })
        );
    }
}
