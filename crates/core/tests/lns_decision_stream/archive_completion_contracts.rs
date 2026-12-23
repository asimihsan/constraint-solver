// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Successful and compensated archive restarts both require an exact completion.

use super::*;
use constraint_solver_core::{
    LnsArchiveDecisionEvent, LnsArchiveEventKind, LnsArchiveRestoreOutcome, LnsDecisionEvent,
    MultiLevelAcceptancePolicyConfig, SearchableRestoreKind, SearchableRestoreOutcome,
};

#[test]
fn archive_completion_agrees_with_the_actual_restore_and_compensation() {
    for (offsets, expected, forged) in [
        (
            vec![],
            LnsArchiveRestoreOutcome::Restored,
            LnsArchiveRestoreOutcome::RestoreRejected,
        ),
        (
            vec![2, 0],
            LnsArchiveRestoreOutcome::RestoredScoreMismatch,
            LnsArchiveRestoreOutcome::Restored,
        ),
    ] {
        let mut stream = archive_stream(offsets);
        stream
            .validate()
            .expect("actual archive history must replay");
        assert_eq!(
            archive_action(&mut stream, LnsArchiveEventKind::RestoreCompleted)
                .action
                .restore_outcome,
            Some(expected),
            "the fixture must realize the expected restore branch"
        );
        if expected != LnsArchiveRestoreOutcome::Restored {
            assert!(
                stream.events.iter().any(|event| matches!(
                    event,
                    LnsDecisionEvent::SearchableRestoreTransition(transition)
                        if transition.kind == SearchableRestoreKind::Compensation
                            && transition.outcome == SearchableRestoreOutcome::Compensated
                )),
                "the failure fixture must realize successful compensation"
            );
        }
        archive_action(&mut stream, LnsArchiveEventKind::RestoreCompleted)
            .action
            .restore_outcome = Some(forged);
        assert_eq!(
            stream.validate(),
            Err(LnsDecisionStreamError::InvalidRestoreAdvancement),
            "the completion must agree with the archive attempt even when search can continue"
        );
    }
}

#[test]
fn archive_selection_outcome_agrees_with_entry_eligibility() {
    let mut selected = archive_stream(vec![]);
    let mut no_entry = no_entry_stream();
    for (stream, actual, false_claim) in [
        (
            &mut selected,
            LnsArchiveRestoreOutcome::NotAttempted,
            LnsArchiveRestoreOutcome::RestoreRejected,
        ),
        (
            &mut no_entry,
            LnsArchiveRestoreOutcome::NoEligibleEntry,
            LnsArchiveRestoreOutcome::NotAttempted,
        ),
    ] {
        stream
            .validate()
            .expect("actual archive selection must replay");
        let selection = archive_action(stream, LnsArchiveEventKind::RestartSelected);
        assert_eq!(
            selection.action.restore_outcome,
            Some(actual),
            "the fixture must exercise the intended selection state"
        );
        selection.action.restore_outcome = Some(false_claim);
        assert_eq!(
            stream.validate(),
            Err(LnsDecisionStreamError::InvalidArchiveProvenance),
            "a selection must agree with the identity of the entry it names"
        );
    }
}

/// A no-entry restart leaves the searchable visit in place for a later restart.
#[test]
fn a_skipped_restore_does_not_oblige_a_compensation() {
    let stream = no_entry_stream();
    assert_eq!(
        stream.validate(),
        Ok(()),
        "two skipped restarts can replay without compensation"
    );
    let skips = stream
        .events
        .windows(2)
        .filter_map(|pair| {
            if let [
                LnsDecisionEvent::ArchiveAction(selection),
                LnsDecisionEvent::SearchableRestoreTransition(restore),
            ] = pair
                && selection.action.kind == LnsArchiveEventKind::RestartSelected
                && selection.action.restore_outcome
                    == Some(LnsArchiveRestoreOutcome::NoEligibleEntry)
                && restore.kind == SearchableRestoreKind::Archive
                && restore.outcome == SearchableRestoreOutcome::Skipped
            {
                Some((
                    selection.action.iteration,
                    restore.attempt_ordinal,
                    restore.result_visit.as_ref(),
                    &restore.before_visit,
                ))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert!(
        matches!(skips.as_slice(), [(0, 0, None, first), (1, 1, None, second)] if first == second),
        "both ordinary iterations must select no entry and skip without changing the visit"
    );
}

fn no_entry_stream() -> LnsDecisionStream {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["worse", "worse-again"]);
    let backend = BatchBackend::new(vec![
        ("worse", vec![CandidateSpec::new("candidate:worse", 11, 0)]),
        (
            "worse-again",
            vec![CandidateSpec::new("candidate:worse-again", 12, 0)],
        ),
    ]);
    run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(23, 2).with_archive(
            LnsArchiveOptions::elite(4).with_restart_after_non_improving_iterations(1),
        ),
        LnsDecisionEvidenceContext::new("run:archive-no-entry", "config:archive-no-entry")
            .expect("decision evidence context"),
        &mut RecordingObserver::default(),
    )
    .expect("archive can skip a restart")
    .decision_stream
    .expect("decision stream")
}

fn archive_stream(restore_offsets: Vec<i64>) -> LnsDecisionStream {
    let mut problem = MultiRepairProblem::new(10)
        .with_fingerprints()
        .with_restore_offsets(restore_offsets);
    let mut selector = NamedSelector::new(vec!["best", "late"]);
    let backend = BatchBackend::new(vec![
        ("best", vec![CandidateSpec::new("candidate:best", 5, 0)]),
        ("late", vec![CandidateSpec::new("candidate:late", 6, 0)]),
    ]);
    run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(23, 2)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_archive(
                LnsArchiveOptions::elite(4).with_restart_after_non_improving_iterations(1),
            ),
        LnsDecisionEvidenceContext::new("run:archive-closure", "config:archive-closure")
            .expect("decision evidence context"),
        &mut RecordingObserver::default(),
    )
    .expect("ordinary archive run")
    .decision_stream
    .expect("decision stream")
}

fn archive_action(
    stream: &mut LnsDecisionStream,
    kind: LnsArchiveEventKind,
) -> &mut LnsArchiveDecisionEvent {
    stream
        .events
        .iter_mut()
        .find_map(|event| {
            if let LnsDecisionEvent::ArchiveAction(record) = event
                && record.action.kind == kind
            {
                Some(record.as_mut())
            } else {
                None
            }
        })
        .expect("expected archive action")
}
