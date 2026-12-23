// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Trace and log projections derived from typed observability records.

use serde::{Deserialize, Serialize};

use super::field_render::log_line_text;
use super::search::{
    SearchEventObservabilityRecord, acceptance_outcome_label, trace_event_kind_label,
};
use super::{
    ObservabilityEventName, ObservabilityField, ObservabilityFieldKey, ObservabilitySpan,
    SolveSummaryRecord, field,
};

#[path = "projection_lns.rs"]
mod projection_lns;

/// Serialization version for JSONL observability trace-event envelopes.
pub const OBSERVABILITY_TRACE_EVENT_SCHEMA_VERSION: u32 = 1;

/// A record that can project itself into trace/log events.
pub trait ObservabilityProjection {
    /// Builds a structured event suitable for tracing backends.
    #[must_use]
    fn trace_event(&self) -> ObservabilityTraceEvent;

    /// Builds a human-readable log line from the structured trace event.
    #[must_use]
    fn log_line(&self) -> ObservabilityLogLine {
        self.trace_event().to_log_line()
    }
}

/// Structured event projection for tracing/logging systems.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ObservabilityTraceEvent {
    /// Version of this JSONL envelope.
    pub schema_version: u32,
    /// Stable event name.
    pub event_name: ObservabilityEventName,
    /// Stable span fields.
    pub span: ObservabilitySpan,
    /// Typed scalar fields for trace/log sinks.
    pub fields: Vec<ObservabilityField>,
}

impl ObservabilityTraceEvent {
    /// Creates a trace event projection.
    #[must_use]
    pub const fn new(
        event_name: ObservabilityEventName,
        span: ObservabilitySpan,
        fields: Vec<ObservabilityField>,
    ) -> Self {
        Self {
            schema_version: OBSERVABILITY_TRACE_EVENT_SCHEMA_VERSION,
            event_name,
            span,
            fields,
        }
    }

    /// Derives a human-readable log line from this structured event.
    #[must_use]
    pub fn to_log_line(&self) -> ObservabilityLogLine {
        ObservabilityLogLine {
            event_name: self.event_name,
            message: format!(
                "{} phase={}",
                self.event_name.label(),
                self.span.phase.label()
            ),
            fields: self.fields.clone(),
        }
    }

    /// Decodes a trace-event JSONL envelope and rejects stale/future versions.
    pub fn from_json(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        serde_json::from_slice(bytes)
    }
}

#[derive(Deserialize)]
struct UncheckedObservabilityTraceEvent {
    schema_version: u32,
    event_name: ObservabilityEventName,
    span: ObservabilitySpan,
    fields: Vec<ObservabilityField>,
}

impl<'de> Deserialize<'de> for ObservabilityTraceEvent {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = UncheckedObservabilityTraceEvent::deserialize(deserializer)?;
        if value.schema_version != OBSERVABILITY_TRACE_EVENT_SCHEMA_VERSION {
            return Err(serde::de::Error::custom(format!(
                "unsupported observability trace-event schema version {}; expected {}",
                value.schema_version, OBSERVABILITY_TRACE_EVENT_SCHEMA_VERSION
            )));
        }
        Ok(Self {
            schema_version: value.schema_version,
            event_name: value.event_name,
            span: value.span,
            fields: value.fields,
        })
    }
}

/// Human-readable log projection derived from a trace event.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ObservabilityLogLine {
    /// Stable event name.
    pub event_name: ObservabilityEventName,
    /// Human-readable message derived from the event/span.
    pub message: String,
    /// Same typed scalar fields used by trace sinks.
    pub fields: Vec<ObservabilityField>,
}

impl ObservabilityLogLine {
    /// Renders this compact log line as stable key/value text.
    #[must_use]
    pub fn to_text(&self) -> String {
        log_line_text(self)
    }
}

impl ObservabilityProjection for SolveSummaryRecord {
    fn trace_event(&self) -> ObservabilityTraceEvent {
        ObservabilityTraceEvent::new(
            self.event_name,
            self.span.clone(),
            vec![
                field(
                    ObservabilityFieldKey::SourceModel,
                    self.source_model.clone(),
                ),
                field(ObservabilityFieldKey::Backend, self.backend.clone()),
                field(ObservabilityFieldKey::Target, self.target.label()),
                field(ObservabilityFieldKey::Status, status_label(&self.status)),
                field(
                    ObservabilityFieldKey::ProofStatus,
                    self.proof_status.label(),
                ),
                field(
                    ObservabilityFieldKey::CheckerStatus,
                    self.checker_status.label(),
                ),
            ],
        )
    }
}

impl ObservabilityProjection for SearchEventObservabilityRecord {
    fn trace_event(&self) -> ObservabilityTraceEvent {
        let mut fields = vec![
            field(ObservabilityFieldKey::Iteration, self.iteration),
            field(
                ObservabilityFieldKey::SearchEventKind,
                trace_event_kind_label(&self.kind),
            ),
            field(
                ObservabilityFieldKey::DirtyRegionCount,
                self.dirty_region_count,
            ),
        ];
        if let Some(move_key) = &self.move_key {
            fields.push(field(ObservabilityFieldKey::MoveKey, move_key.as_str()));
        }
        if let Some(score) = &self.score {
            append_score_observation_fields(&mut fields, None, score);
        }
        if let Some(outcome) = self.acceptance_outcome {
            fields.push(field(
                ObservabilityFieldKey::AcceptanceDecision,
                acceptance_outcome_label(outcome),
            ));
        }
        if let Some(note) = &self.note {
            fields.push(field(ObservabilityFieldKey::Note, note.clone()));
        }

        ObservabilityTraceEvent::new(self.event_name, self.span.clone(), fields)
    }
}

pub(super) fn append_score_observation_fields(
    fields: &mut Vec<ObservabilityField>,
    role: Option<&'static str>,
    score: &super::ScoreObservation,
) {
    fields.push(field(
        ObservabilityFieldKey::ScoreObservation,
        serde_json::json!({ "role": role, "score": score }).to_string(),
    ));
    if let Some(score_role) = role {
        fields.push(field(ObservabilityFieldKey::ScoreRole, score_role));
    }
    fields.push(field(
        ObservabilityFieldKey::ScoreSchema,
        score.schema.name.clone(),
    ));
    fields.push(field(
        ObservabilityFieldKey::ScoreSchemaVersion,
        u64::from(score.schema.version),
    ));
    fields.push(field(
        ObservabilityFieldKey::ScoreEvaluationStatus,
        match score.status {
            super::ObservedEvaluationStatus::ModelFeasible => "model_feasible",
            super::ObservedEvaluationStatus::ModelInfeasible => "model_infeasible",
            super::ObservedEvaluationStatus::NotEvaluated => "not_evaluated",
        },
    ));
    for (level_id, value) in score.schema.levels.iter().zip(&score.values) {
        fields.push(field(
            ObservabilityFieldKey::ScoreLevelId,
            level_id.as_str(),
        ));
        fields.push(field(ObservabilityFieldKey::ScoreLevelValue, *value));
    }
}

const fn status_label(status: &crate::CpSolveStatus) -> &'static str {
    match status {
        crate::CpSolveStatus::Optimal => "optimal",
        crate::CpSolveStatus::Feasible => "feasible",
        crate::CpSolveStatus::Infeasible => "infeasible",
        crate::CpSolveStatus::Unknown => "unknown",
        crate::CpSolveStatus::Unsupported { .. } => "unsupported",
    }
}
