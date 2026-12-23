// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Archive event construction helpers.

use super::report::{
    LnsArchiveEntryReport, LnsArchiveEvent, LnsArchiveEventKind, LnsArchiveRestoreOutcome,
    LnsArchiveRetentionMode, LnsArchiveSelectionReason,
};

pub(super) const fn unavailable_event(iteration: u64, capacity: usize) -> LnsArchiveEvent {
    LnsArchiveEvent {
        iteration,
        kind: LnsArchiveEventKind::Disabled,
        fingerprint: None,
        source_accepted_iteration: None,
        entry_originating_proposal: None,
        causing_proposal: None,
        score: None,
        archive_size: 0,
        capacity,
        retention: None,
        selection_reason: None,
        restore_outcome: None,
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "both archive provenance roles stay explicit"
)]
pub(super) fn archive_event(
    iteration: u64,
    kind: LnsArchiveEventKind,
    entry: &LnsArchiveEntryReport,
    archive_size: usize,
    capacity: usize,
    retention: Option<LnsArchiveRetentionMode>,
    causing_proposal: Option<crate::LnsProposalOriginToken>,
) -> LnsArchiveEvent {
    LnsArchiveEvent {
        iteration,
        kind,
        fingerprint: Some(entry.fingerprint.clone()),
        source_accepted_iteration: Some(entry.accepted_iteration),
        entry_originating_proposal: entry.originating_proposal.clone(),
        causing_proposal,
        score: Some(entry.score.clone()),
        archive_size,
        capacity,
        retention,
        selection_reason: None,
        restore_outcome: None,
    }
}

pub(super) const fn restart_event_without_entry(
    iteration: u64,
    archive_size: usize,
    capacity: usize,
    selection_reason: LnsArchiveSelectionReason,
) -> LnsArchiveEvent {
    LnsArchiveEvent {
        iteration,
        kind: LnsArchiveEventKind::RestartSelected,
        fingerprint: None,
        source_accepted_iteration: None,
        entry_originating_proposal: None,
        causing_proposal: None,
        score: None,
        archive_size,
        capacity,
        retention: None,
        selection_reason: Some(selection_reason),
        restore_outcome: Some(LnsArchiveRestoreOutcome::NoEligibleEntry),
    }
}

pub(super) fn restart_selected_event(
    iteration: u64,
    entry: &LnsArchiveEntryReport,
    archive_size: usize,
    capacity: usize,
    selection_reason: LnsArchiveSelectionReason,
) -> LnsArchiveEvent {
    LnsArchiveEvent {
        iteration,
        kind: LnsArchiveEventKind::RestartSelected,
        fingerprint: Some(entry.fingerprint.clone()),
        source_accepted_iteration: Some(entry.accepted_iteration),
        entry_originating_proposal: entry.originating_proposal.clone(),
        causing_proposal: None,
        score: Some(entry.score.clone()),
        archive_size,
        capacity,
        retention: None,
        selection_reason: Some(selection_reason),
        restore_outcome: Some(LnsArchiveRestoreOutcome::NotAttempted),
    }
}

pub(super) fn restore_completed_event(
    iteration: u64,
    entry: &LnsArchiveEntryReport,
    archive_size: usize,
    capacity: usize,
    restore_outcome: LnsArchiveRestoreOutcome,
) -> LnsArchiveEvent {
    LnsArchiveEvent {
        iteration,
        kind: LnsArchiveEventKind::RestoreCompleted,
        fingerprint: Some(entry.fingerprint.clone()),
        source_accepted_iteration: Some(entry.accepted_iteration),
        entry_originating_proposal: entry.originating_proposal.clone(),
        causing_proposal: None,
        score: Some(entry.score.clone()),
        archive_size,
        capacity,
        retention: None,
        selection_reason: None,
        restore_outcome: Some(restore_outcome),
    }
}
