// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Objective-pair authority at terminal best-state restoration.

use super::*;
use crate::capacity_contracts::{ScriptedEvaluator, objective_context, objective_score};
use constraint_solver_core::{
    ControllerObservation, ControllerObservationInput, LnsFinalStateOutcome, LnsFinalStatePolicy,
    LnsRestoreScore, LnsRunError, MultiLevelAcceptancePolicyConfig, ObjectiveObservationRole,
    ObjectiveRestoreCaptureError, RunMetadata, RunTier, TerminalObjectiveRestoreError,
    lns::run_lns_with_decision_and_objective_evidence,
};

#[test]
fn legacy_rows_keep_distinct_current_and_best_after_nonimprovement() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["best", "worse", "witness"]);
    let backend = BatchBackend::new(vec![
        ("best", vec![CandidateSpec::new("candidate:best", 0, 10)]),
        ("worse", vec![CandidateSpec::new("candidate:worse", 5, 5)]),
        (
            "witness",
            vec![CandidateSpec::new("candidate:witness", 3, 0)],
        ),
    ]);
    let report = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(19, 3)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_archive(LnsArchiveOptions::disabled()),
        objective_context("run:legacy-authority-roles"),
        &mut ScriptedEvaluator::valid(),
        &mut RecordingObserver::default(),
    )
    .expect("legacy role witness");
    assert!(report.iterations[1].accepted);
    let iteration = &report.iterations[2];
    assert_eq!(iteration.pre_repair_score, objective_score(5));
    assert_eq!(iteration.best_score, objective_score(0));
    let row = iteration
        .candidate_evaluations
        .first()
        .expect("ordinary row");
    let objective = row.objective_evidence().expect("typed ordinary objective");
    assert_ne!(objective.current, objective.best_so_far);

    let run = RunMetadata::new(
        "fixture",
        "legacy",
        "hash:legacy",
        report.seed,
        RunTier::Dev,
    );
    let controller =
        ControllerObservation::from_report(ControllerObservationInput::new(&run, &report, 2))
            .expect("controller row");
    assert_eq!(
        controller.state.candidate_evaluations,
        iteration.candidate_evaluations
    );
    let wire = serde_json::to_vec(&controller).expect("encode controller");
    let decoded: ControllerObservation = serde_json::from_slice(&wire).expect("decode controller");
    assert!(
        decoded.state.candidate_evaluations[0]
            .objective_evidence()
            .is_none()
    );
    assert_ne!(decoded.state, controller.state);
    assert_eq!(
        serde_json::to_vec(&decoded).expect("encode decoded controller"),
        wire
    );

    let stream = report.decision_stream.as_ref().expect("canonical stream");
    let proposal = stream
        .proposal_decisions()
        .find(|proposal| proposal.identity.origin_token() == row.proposal_origin)
        .expect("witness proposal");
    let binding = |role| {
        proposal
            .objective_bindings()
            .iter()
            .find(|binding| binding.role == role)
            .expect("objective role binding")
    };
    assert_eq!(
        binding(ObjectiveObservationRole::Current).snapshot,
        *objective.current.snapshot()
    );
    assert_eq!(
        binding(ObjectiveObservationRole::BestSoFar).snapshot,
        *objective.best_so_far.snapshot()
    );
    assert_ne!(
        binding(ObjectiveObservationRole::Current).snapshot,
        binding(ObjectiveObservationRole::BestSoFar).snapshot
    );
    stream.validate().expect("canonical stream validation");
}

fn terminal_fixture() -> (MultiRepairProblem, NamedSelector, BatchBackend, LnsOptions) {
    (
        MultiRepairProblem::new(10).with_fingerprints(),
        NamedSelector::new(vec!["best", "worse"]),
        BatchBackend::new(vec![
            ("best", vec![CandidateSpec::new("candidate:best", 0, 10)]),
            ("worse", vec![CandidateSpec::new("candidate:worse", 5, 5)]),
        ]),
        LnsOptions::synthetic(19, 2)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_archive(LnsArchiveOptions::disabled())
            .with_final_state_policy(LnsFinalStatePolicy::RestoreBestKnown),
    )
}

#[test]
fn objective_terminal_restore_captures_and_installs_stored_best_once() {
    let (mut problem, mut selector, backend, options) = terminal_fixture();
    let mut evaluator = ScriptedEvaluator::valid();
    let mut observer = RecordingObserver::default();
    let report = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        objective_context("run:objective-terminal-valid"),
        &mut evaluator,
        &mut observer,
    )
    .expect("terminal best restore");

    assert_eq!(problem.focus, 0);
    assert_eq!(report.returned_score, objective_score(0));
    assert_eq!(
        report.final_state.outcome,
        LnsFinalStateOutcome::RestoredBestKnown
    );
    assert_eq!(evaluator.calls, 6, "run, two trial/commit pairs, restore");
    assert!(
        observer
            .events()
            .iter()
            .any(|event| matches!(event, LnsLifecycleEvent::TerminalFinalRestore { .. }))
    );
}

#[test]
fn terminal_restore_observes_live_fingerprint_without_a_live_snapshot() {
    for objective in [false, true] {
        let (mut problem, mut selector, backend, options) = terminal_fixture();
        problem.unavailable_snapshot_at = Some(5);
        let mut observer = RecordingObserver::default();
        let context = if objective {
            objective_context("run:terminal-without-live-snapshot")
        } else {
            LnsDecisionEvidenceContext::new("run:terminal-without-live-snapshot", "config:test")
                .expect("score-only context")
        };
        let report = if objective {
            run_lns_with_decision_and_objective_evidence(
                &mut problem,
                &mut selector,
                &backend,
                options,
                context,
                &mut ScriptedEvaluator::valid(),
                &mut observer,
            )
        } else {
            run_lns_with_decision_evidence(
                &mut problem,
                &mut selector,
                &backend,
                options,
                context,
                &mut observer,
            )
        }
        .expect("earlier best snapshot remains available");
        assert_eq!(
            report.final_state.outcome,
            LnsFinalStateOutcome::RestoredBestKnown
        );
        assert!(observer.events().iter().any(|event| matches!(
            event,
            LnsLifecycleEvent::TerminalFinalRestore { identity, .. }
                if identity.pre_fingerprint.as_ref().is_some_and(|fingerprint| fingerprint.as_str() == "focus:5")
        )));
    }
}

#[test]
fn objective_terminal_mismatch_compensates_prior_pair_once() {
    let (mut problem, mut selector, backend, options) = terminal_fixture();
    problem.restore_offsets = vec![1, 0];
    let mut evaluator = ScriptedEvaluator::valid();
    let mut observer = RecordingObserver::default();
    let error = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        objective_context("run:objective-terminal-mismatch"),
        &mut evaluator,
        &mut observer,
    )
    .expect_err("terminal mismatch must terminate after compensation");

    assert_eq!(
        error,
        LnsRunError::TerminalObjectiveRestore(TerminalObjectiveRestoreError {
            primary: ObjectiveRestoreCaptureError::ScoreMismatch,
            compensation: None,
        })
    );
    assert_eq!(problem.focus, 5);
    assert_eq!(
        evaluator.calls, 7,
        "failed restore and compensation capture once each"
    );
    let observed = observer
        .events()
        .iter()
        .filter_map(|event| {
            if let LnsLifecycleEvent::TerminalFinalRestore { identity, .. } = event {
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
                &LnsRestoreScore::Observed(objective_score(5)),
                &LnsRestoreScore::Observed(objective_score(1))
            ),
            (
                &LnsRestoreScore::Observed(objective_score(1)),
                &LnsRestoreScore::Observed(objective_score(5))
            ),
        ]
    );
}

#[test]
fn objective_terminal_capture_failure_compensates_once() {
    let (mut problem, mut selector, backend, options) = terminal_fixture();
    let mut evaluator = ScriptedEvaluator::failing_at(6);
    let mut observer = RecordingObserver::default();
    let error = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        objective_context("run:objective-terminal-capture-failure"),
        &mut evaluator,
        &mut observer,
    )
    .expect_err("terminal capture failure must compensate");

    assert!(matches!(
        error,
        LnsRunError::TerminalObjectiveRestore(TerminalObjectiveRestoreError {
            primary: ObjectiveRestoreCaptureError::Capture { .. },
            compensation: None,
        })
    ));
    assert_eq!(problem.focus, 5);
    assert_eq!(evaluator.calls, 7);
    let observed = observer
        .events()
        .iter()
        .filter_map(|event| {
            if let LnsLifecycleEvent::TerminalFinalRestore { identity, .. } = event {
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
    assert_eq!(**initial, LnsRestoreScore::Observed(objective_score(5)));
    assert!(matches!(
        missing_after_restore,
        LnsRestoreScore::Unavailable(cause) if matches!(cause.as_ref(), ObjectiveRestoreCaptureError::Capture { .. })
    ));
    assert_eq!(missing_before_compensation, missing_after_restore);
    assert_eq!(**recovered, LnsRestoreScore::Observed(objective_score(5)));
}

#[test]
fn objective_terminal_preserves_primary_and_compensation_capture_failures() {
    let (mut problem, mut selector, backend, options) = terminal_fixture();
    problem.restore_offsets = vec![1, 0];
    let mut evaluator = ScriptedEvaluator::failing_at(7);
    let error = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        objective_context("run:objective-terminal-compensation-failure"),
        &mut evaluator,
        &mut RecordingObserver::default(),
    )
    .expect_err("terminal compensation capture failure must remain attached");

    assert!(matches!(
        error,
        LnsRunError::TerminalObjectiveRestore(TerminalObjectiveRestoreError {
            primary: ObjectiveRestoreCaptureError::ScoreMismatch,
            compensation: Some(ObjectiveRestoreCaptureError::Capture { .. }),
        })
    ));
    assert_eq!(problem.focus, 5);
    assert_eq!(evaluator.calls, 7);
}

#[test]
fn objective_terminal_restore_checks_identity_with_equal_score_and_ledger() {
    for (recovery_override, expected_compensation) in [
        (None, None),
        (
            Some("wrong-compensation"),
            Some(ObjectiveRestoreCaptureError::FingerprintMismatch),
        ),
    ] {
        let (mut problem, mut selector, backend, options) = terminal_fixture();
        problem.restore_fingerprint_overrides = vec![Some("wrong-state"), recovery_override];
        let mut evaluator = ScriptedEvaluator::valid();
        let error = run_lns_with_decision_and_objective_evidence(
            &mut problem,
            &mut selector,
            &backend,
            options,
            objective_context("run:objective-terminal-identity"),
            &mut evaluator,
            &mut RecordingObserver::default(),
        )
        .expect_err("terminal restore cannot establish a different state");
        assert_eq!(problem.focus, 5);
        assert_eq!(evaluator.calls, 7);
        assert_eq!(
            error,
            LnsRunError::TerminalObjectiveRestore(TerminalObjectiveRestoreError {
                primary: ObjectiveRestoreCaptureError::FingerprintMismatch,
                compensation: expected_compensation,
            })
        );
    }
}
