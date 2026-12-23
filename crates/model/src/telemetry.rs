// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic search telemetry.

use serde::{Deserialize, Serialize};

use crate::{EvaluatedScore, MoveKey, MultiLevelAcceptanceReport, RegionKey};

/// Serialization version for deterministic search trace events.
pub const TRACE_EVENT_SCHEMA_VERSION: u32 = 1;

/// Event emitted by the search and repair machinery.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TraceEvent {
    /// Version of this serialized trace-event schema.
    pub schema_version: u32,
    /// Iteration that produced the event.
    pub iteration: u64,
    /// Event kind.
    pub kind: TraceEventKind,
    /// Move associated with the event.
    pub move_key: Option<MoveKey>,
    /// Score observed for the event.
    pub score: Option<EvaluatedScore>,
    /// Dirty regions affected by the event.
    pub dirty_regions: Vec<RegionKey>,
    /// Acceptance-policy evidence for accepted or rejected move candidates.
    pub acceptance: Option<MultiLevelAcceptanceReport>,
    /// Additional deterministic note.
    pub note: Option<String>,
}

/// Stable event category.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum TraceEventKind {
    /// Candidate was evaluated.
    CandidateEvaluated,
    /// Candidate was rejected and undone.
    MoveRejected,
    /// Candidate was accepted and committed.
    MoveAccepted,
    /// Candidate was blocked by tabu memory.
    TabuRejected,
    /// Repair was attempted.
    RepairAttempted,
    /// Search stopped.
    SearchStopped,
}

impl TraceEvent {
    /// Creates a trace event.
    #[must_use]
    pub const fn new(iteration: u64, kind: TraceEventKind) -> Self {
        Self {
            schema_version: TRACE_EVENT_SCHEMA_VERSION,
            iteration,
            kind,
            move_key: None,
            score: None,
            dirty_regions: Vec::new(),
            acceptance: None,
            note: None,
        }
    }

    /// Adds a move key.
    #[must_use]
    pub fn with_move_key(mut self, move_key: MoveKey) -> Self {
        self.move_key = Some(move_key);
        self
    }

    /// Adds a score.
    #[must_use]
    pub fn with_score(mut self, score: EvaluatedScore) -> Self {
        self.score = Some(score);
        self
    }

    /// Adds dirty regions.
    #[must_use]
    pub fn with_dirty_regions(mut self, dirty_regions: Vec<RegionKey>) -> Self {
        self.dirty_regions = dirty_regions;
        self
    }

    /// Adds acceptance evidence.
    #[must_use]
    pub fn with_acceptance(mut self, acceptance: MultiLevelAcceptanceReport) -> Self {
        self.acceptance = Some(acceptance);
        self
    }

    /// Adds a deterministic note.
    #[must_use]
    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }
}

/// In-memory deterministic event sink.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TraceRecorder {
    events: Vec<TraceEvent>,
}

impl TraceRecorder {
    /// Appends an event.
    pub fn push(&mut self, event: TraceEvent) {
        self.events.push(event);
    }

    /// Consumes the recorder and returns its events.
    #[must_use]
    pub fn into_events(self) -> Vec<TraceEvent> {
        self.events
    }
}
