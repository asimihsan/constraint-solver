// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Archive action provenance integration contracts.

use super::*;

#[test]
fn duplicate_fingerprints_do_not_grow_archive() {
    let mut problem = ArchiveProblem::new(10);
    let mut selector = ScriptedSelector::new(vec!["improve", "duplicate"]);
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &ArchiveBackend,
        LnsOptions::synthetic(41, 2)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_archive(
                LnsArchiveOptions::elite(4).with_restart_after_non_improving_iterations(0),
            ),
        LnsDecisionEvidenceContext::new("run:duplicate", "config:archive").expect("context"),
        &mut ArchiveObserver,
    )
    .unwrap_or_else(|error| panic!("LNS run should succeed: {error}"));
    assert_eq!(report.archive.entries.len(), 1);
    let merged = report.iterations[1]
        .archive_events
        .iter()
        .find(|event| event.kind == LnsArchiveEventKind::DuplicateMerged)
        .expect("merge");
    assert_ne!(merged.entry_originating_proposal, merged.causing_proposal);
    let projected = report
        .decision_stream
        .as_ref()
        .expect("stream")
        .archive_actions()
        .find(|event| event.action.kind == LnsArchiveEventKind::DuplicateMerged)
        .expect("event");
    assert_ne!(
        projected.entry_originating_proposal,
        projected.causing_proposal
    );
}

#[test]
fn archive_capacity_evicts_worst_state_deterministically() {
    let mut problem = ArchiveProblem::new(10);
    let mut selector = ScriptedSelector::new(vec!["improve", "better", "best"]);
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &ArchiveBackend,
        LnsOptions::synthetic(41, 3).with_archive(
            LnsArchiveOptions::elite(2).with_restart_after_non_improving_iterations(0),
        ),
        LnsDecisionEvidenceContext::new("run:eviction", "config:archive").expect("context"),
        &mut ArchiveObserver,
    )
    .unwrap_or_else(|error| panic!("LNS run should succeed: {error}"));
    assert_eq!(
        report
            .archive
            .entries
            .iter()
            .map(|entry| entry.score.score.values()[2])
            .collect::<Vec<_>>(),
        vec![3, 4]
    );
    let eviction = report
        .iterations
        .iter()
        .flat_map(|iteration| &iteration.archive_events)
        .find(|event| {
            event.kind == LnsArchiveEventKind::Evicted
                && event.fingerprint.as_ref().map(StateFingerprint::as_str) == Some("focus:5")
        })
        .expect("eviction");
    assert_ne!(
        eviction.entry_originating_proposal,
        eviction.causing_proposal
    );
    let projected = report
        .decision_stream
        .as_ref()
        .expect("stream")
        .archive_actions()
        .find(|event| event.action.kind == LnsArchiveEventKind::Evicted)
        .expect("event");
    assert_ne!(
        projected.entry_originating_proposal,
        projected.causing_proposal
    );
}

#[test]
fn archive_restart_compensates_when_matching_score_has_the_wrong_identity() {
    let mut problem = ArchiveProblem::new(10);
    problem.change_identity_on_next_restore = true;
    let report = run_basin(
        &mut problem,
        archive_options(LnsArchiveSelectionPolicy::BestScoreThenOldest),
        3,
    );
    let selected = restart_selected_event(&report).expect("restart selected");
    assert_eq!(selected.fingerprint, Some(fingerprint(5)));
    assert_eq!(
        selected.score.as_ref().map(|score| score.score.values()),
        Some(&[0, 0, 5][..]),
    );
    let restore = report
        .iterations
        .iter()
        .flat_map(|iteration| &iteration.archive_events)
        .find(|event| event.kind == LnsArchiveEventKind::RestoreCompleted)
        .expect("restart completion");
    assert_eq!(
        restore.restore_outcome,
        Some(LnsArchiveRestoreOutcome::RestoredFingerprintMismatch),
    );
    assert_eq!(problem.state_fingerprint(), Some(fingerprint(5)));
    assert_eq!(problem.current_score(), report.returned_score);
}
