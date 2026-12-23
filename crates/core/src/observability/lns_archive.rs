// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS archive observability rows.

use serde::{Deserialize, Serialize};

use crate::{
    EvaluatedScore, LnsArchiveEvent, LnsArchiveEventKind, LnsArchiveInsertionPolicy,
    LnsArchiveRestartKind, LnsArchiveRestoreOutcome, LnsArchiveRetentionMode,
    LnsArchiveSelectionPolicy, LnsArchiveStatus, LnsIterationReport, LnsReport, RngStreamId,
    SelectorId, StateFingerprint,
};

use super::{ObservabilityEventName, ObservabilityPhase, ObservabilitySpan, RunMetadata};

/// JSONL-friendly row for one LNS complete-state archive event.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsArchiveObservabilityRecord {
    /// Stable event name.
    pub event_name: ObservabilityEventName,
    /// Stable span fields for trace/log projections.
    pub span: ObservabilitySpan,
    /// Run identity and benchmark metadata.
    pub run: RunMetadata,
    /// Fixture or scenario name.
    pub fixture: String,
    /// Iteration associated with the archive event.
    pub iteration: u64,
    /// Neighborhood that produced the iteration.
    pub neighborhood: String,
    /// Producer or child selector ID that produced the iteration.
    pub selector_id: Option<SelectorId>,
    /// Aggregate archive lifecycle status for the run.
    pub archive_status: LnsArchiveStatus,
    /// Archive event category.
    pub event_kind: LnsArchiveEventKind,
    /// Domain-owned complete-state fingerprint, when the event has one.
    pub fingerprint: Option<StateFingerprint>,
    /// Iteration that originally accepted the archived state.
    pub source_accepted_iteration: Option<u64>,
    /// Score attached to the archived state.
    pub score: Option<EvaluatedScore>,
    /// Archive size after this event.
    pub archive_size: usize,
    /// Configured archive capacity.
    pub capacity: usize,
    /// Configured insertion/eviction policy.
    pub insertion_policy: LnsArchiveInsertionPolicy,
    /// Selection policy used by restart events.
    pub selection_policy: LnsArchiveSelectionPolicy,
    /// Retention mode for insertion/eviction events.
    pub retention: Option<LnsArchiveRetentionMode>,
    /// Whether a restart was intensifying or diversifying.
    pub restart_kind: Option<LnsArchiveRestartKind>,
    /// Restore outcome for restart/restore events.
    pub restore_outcome: Option<LnsArchiveRestoreOutcome>,
    /// Non-improving iteration count that triggered a restart.
    pub non_improving_iterations: Option<u64>,
    /// Stable selection reason label.
    pub selection_reason: Option<String>,
    /// RNG stream used for randomized archive selection.
    pub rng_stream_id: Option<RngStreamId>,
}

impl LnsArchiveObservabilityRecord {
    pub(in crate::observability::lns) fn from_event(
        report: &LnsReport,
        iteration: &LnsIterationReport,
        event: &LnsArchiveEvent,
        options: &super::LnsObservabilityOptions,
    ) -> Self {
        let selection_reason = event.selection_reason.as_ref();
        Self {
            event_name: ObservabilityEventName::LnsArchive,
            span: ObservabilitySpan::new(ObservabilityPhase::LnsArchive, &options.run)
                .with_backend(iteration.backend.clone())
                .with_iteration(event.iteration),
            run: options.run.clone(),
            fixture: report.fixture.clone(),
            iteration: event.iteration,
            neighborhood: iteration.neighborhood.name.clone(),
            selector_id: iteration.neighborhood.selector_id.clone(),
            archive_status: report.archive.status,
            event_kind: event.kind,
            fingerprint: event.fingerprint.clone(),
            source_accepted_iteration: event.source_accepted_iteration,
            score: event.score.clone(),
            archive_size: event.archive_size,
            capacity: event.capacity,
            insertion_policy: report.archive.insertion_policy,
            selection_policy: selection_reason
                .map_or(report.archive.selection_policy, |restart_reason| {
                    restart_reason.policy
                }),
            retention: event.retention,
            restart_kind: selection_reason.and_then(|restart_reason| restart_reason.restart_kind),
            restore_outcome: event.restore_outcome,
            non_improving_iterations: selection_reason
                .map(|restart_reason| restart_reason.non_improving_iterations),
            selection_reason: selection_reason.map(|restart_reason| restart_reason.label.clone()),
            rng_stream_id: selection_reason
                .and_then(|restart_reason| restart_reason.rng.as_ref())
                .map(|rng| rng.stream_id.clone()),
        }
    }
}
