// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Complete-state archive and restart policy for LNS.
//!
#![cfg_attr(doc, doc = include_str!("../docs/lns_complete_state_archive.md"))]

#[path = "archive/events.rs"]
mod events;
#[path = "archive/options.rs"]
mod options;
#[path = "archive/report.rs"]
mod report;
#[path = "archive/schedule.rs"]
mod schedule;
#[path = "archive/state.rs"]
mod state;

pub use options::{
    DEFAULT_ARCHIVE_CAPACITY, DEFAULT_ARCHIVE_RESTART_AFTER_NON_IMPROVING_ITERATIONS,
    LnsArchiveInsertionPolicy, LnsArchiveOptions, LnsArchiveSelectionPolicy,
};
pub use report::{
    LNS_ARCHIVE_REPORT_SCHEMA_VERSION, LnsArchiveEntryReport, LnsArchiveEvent, LnsArchiveEventKind,
    LnsArchiveFeedback, LnsArchiveReport, LnsArchiveRestartKind, LnsArchiveRestoreOutcome,
    LnsArchiveRetentionMode, LnsArchiveSelectionReason, LnsArchiveStatus,
};
pub(super) use schedule::maximal_schedule;
pub(in crate::lns) use state::LnsArchiveState;
