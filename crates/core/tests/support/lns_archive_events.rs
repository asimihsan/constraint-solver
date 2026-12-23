// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Shared archive event fixtures.

#[path = "normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use constraint_solver_core::{
    EvaluatedScore, LnsArchiveEvent, LnsArchiveEventKind, LnsArchiveOptions,
    LnsArchiveRestoreOutcome, LnsArchiveSelectionPolicy, StateFingerprint,
};

/// Builds a normalized score for archive feedback-only fixtures.
pub fn normalized_archive_feedback_score(value: i64) -> EvaluatedScore {
    normalized_score(value, 0)
}

/// Builds the enabled archive options shared by archive contract tests.
pub const fn archive_options(selection_policy: LnsArchiveSelectionPolicy) -> LnsArchiveOptions {
    LnsArchiveOptions::elite(4)
        .with_restart_after_non_improving_iterations(1)
        .with_selection_policy(selection_policy)
}

/// Clones iteration archive events for deterministic equality assertions.
pub fn archive_events(report: &constraint_solver_core::LnsReport) -> Vec<Vec<LnsArchiveEvent>> {
    report
        .iterations
        .iter()
        .map(|iteration| iteration.archive_events.clone())
        .collect()
}

/// Finds the archive event that identifies the selected restart seed.
pub fn restart_selected_event(
    report: &constraint_solver_core::LnsReport,
) -> Option<&LnsArchiveEvent> {
    report
        .iterations
        .iter()
        .flat_map(|iteration| &iteration.archive_events)
        .find(|event| event.kind == LnsArchiveEventKind::RestartSelected)
}

/// Builds a successful archive restoration feedback event.
pub fn restored_event() -> LnsArchiveEvent {
    event(
        LnsArchiveEventKind::RestoreCompleted,
        LnsArchiveRestoreOutcome::Restored,
    )
}

/// Builds an archive restart-selection feedback event.
pub fn restart_started_event() -> LnsArchiveEvent {
    event(
        LnsArchiveEventKind::RestartSelected,
        LnsArchiveRestoreOutcome::NotAttempted,
    )
}

fn event(kind: LnsArchiveEventKind, restore_outcome: LnsArchiveRestoreOutcome) -> LnsArchiveEvent {
    LnsArchiveEvent {
        iteration: 1,
        kind,
        fingerprint: Some(StateFingerprint::from("focus:5")),
        source_accepted_iteration: Some(0),
        entry_originating_proposal: None,
        causing_proposal: None,
        score: Some(normalized_score(5, 0)),
        archive_size: 2,
        capacity: 4,
        retention: None,
        selection_reason: None,
        restore_outcome: Some(restore_outcome),
    }
}
