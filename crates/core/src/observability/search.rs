// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Search observability projections.

use serde::{Deserialize, Serialize};

use crate::{
    MoveKey,
    policy::AcceptanceOutcome,
    telemetry::{TraceEvent, TraceEventKind},
};

use super::{
    ObservabilityEventName, ObservabilityPhase, ObservabilitySpan, RunMetadata, ScoreObservation,
};

/// JSONL-friendly row for one deterministic search telemetry event.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SearchEventObservabilityRecord {
    /// Stable event name.
    pub event_name: ObservabilityEventName,
    /// Stable span fields for trace/log projections.
    pub span: ObservabilitySpan,
    /// Run identity and benchmark metadata.
    pub run: RunMetadata,
    /// Iteration that produced the search event.
    pub iteration: u64,
    /// Stable search event category.
    pub kind: TraceEventKind,
    /// Move associated with this event, when available.
    pub move_key: Option<MoveKey>,
    /// Score observed for this event, when available.
    pub score: Option<ScoreObservation>,
    /// Number of dirty regions affected by this event.
    pub dirty_region_count: usize,
    /// Acceptance outcome for accepted or rejected move candidates.
    pub acceptance_outcome: Option<AcceptanceOutcome>,
    /// Deterministic note emitted by the search machinery.
    pub note: Option<String>,
}

impl SearchEventObservabilityRecord {
    /// Builds a search observability row from deterministic search telemetry.
    #[must_use]
    pub fn from_trace_event(run: RunMetadata, event: &TraceEvent) -> Self {
        Self {
            event_name: ObservabilityEventName::Search,
            span: ObservabilitySpan::new(ObservabilityPhase::Search, &run)
                .with_iteration(event.iteration),
            run,
            iteration: event.iteration,
            kind: event.kind.clone(),
            move_key: event.move_key.clone(),
            score: event.score.as_ref().map(ScoreObservation::from),
            dirty_region_count: event.dirty_regions.len(),
            acceptance_outcome: event
                .acceptance
                .as_ref()
                .map(|acceptance| acceptance.outcome),
            note: event.note.clone(),
        }
    }
}

pub(in crate::observability) const fn trace_event_kind_label(
    kind: &TraceEventKind,
) -> &'static str {
    match kind {
        TraceEventKind::CandidateEvaluated => "candidate-evaluated",
        TraceEventKind::MoveRejected => "move-rejected",
        TraceEventKind::MoveAccepted => "move-accepted",
        TraceEventKind::TabuRejected => "tabu-rejected",
        TraceEventKind::RepairAttempted => "repair-attempted",
        TraceEventKind::SearchStopped => "search-stopped",
    }
}

pub(in crate::observability) const fn acceptance_outcome_label(
    outcome: AcceptanceOutcome,
) -> &'static str {
    match outcome {
        AcceptanceOutcome::AcceptedImprovement => "accepted-improvement",
        AcceptanceOutcome::AcceptedNonImprovement => "accepted-non-improvement",
        AcceptanceOutcome::Rejected => "rejected",
    }
}
