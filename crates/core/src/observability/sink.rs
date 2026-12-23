// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Runtime observability sinks.

use std::io::{self, Write};

use serde::Serialize;
use thiserror::Error;

#[cfg(feature = "tracing")]
use super::field_render::field_pairs;
use super::field_render::write_log_line;
use super::{ObservabilityLogLine, ObservabilityProjection, ObservabilityTraceEvent};

#[cfg(feature = "tracing")]
#[path = "sink_trace_fields.rs"]
mod sink_trace_fields;
#[cfg(feature = "tracing")]
use sink_trace_fields::TraceFieldValues;

/// Error emitted while writing user-requested observability evidence.
#[derive(Debug, Error)]
pub enum ObservabilitySinkError {
    /// The sink could not serialize a typed event.
    #[error("observability serialization failed: {0}")]
    Serialize(#[from] serde_json::Error),
    /// The sink could not write to its target.
    #[error("observability sink write failed: {0}")]
    Write(#[from] io::Error),
}

/// Receives typed observability records as they are produced.
///
/// Implementations derive logs, trace events, or JSONL from the typed record.
/// The typed record remains the source of truth, so callers do not need a
/// parallel string-only evidence channel.
pub trait ObservabilitySink<Record>
where
    Record: ObservabilityProjection + Serialize,
{
    /// Emits one typed observability record.
    fn observe(&mut self, record: &Record) -> Result<(), ObservabilitySinkError>;
}

/// Sink that deliberately ignores records.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct NoopObservabilitySink;

impl<Record> ObservabilitySink<Record> for NoopObservabilitySink
where
    Record: ObservabilityProjection + Serialize,
{
    fn observe(&mut self, _record: &Record) -> Result<(), ObservabilitySinkError> {
        Ok(())
    }
}

/// In-memory sink for tests, examples, and small diagnostic runs.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CollectingObservabilitySink {
    trace_events: Vec<ObservabilityTraceEvent>,
    log_lines: Vec<ObservabilityLogLine>,
}

impl CollectingObservabilitySink {
    /// Returns collected trace events.
    #[must_use]
    pub fn trace_events(&self) -> &[ObservabilityTraceEvent] {
        &self.trace_events
    }

    /// Returns collected compact log lines.
    #[must_use]
    pub fn log_lines(&self) -> &[ObservabilityLogLine] {
        &self.log_lines
    }

    /// Consumes the sink and returns collected trace events.
    #[must_use]
    pub fn into_trace_events(self) -> Vec<ObservabilityTraceEvent> {
        self.trace_events
    }
}

impl<Record> ObservabilitySink<Record> for CollectingObservabilitySink
where
    Record: ObservabilityProjection + Serialize,
{
    fn observe(&mut self, record: &Record) -> Result<(), ObservabilitySinkError> {
        self.trace_events.push(record.trace_event());
        self.log_lines.push(record.log_line());
        Ok(())
    }
}

/// Streaming JSONL sink for structured trace/log events.
pub struct JsonlEventObservabilitySink<Writer> {
    writer: Writer,
}

impl<Writer> JsonlEventObservabilitySink<Writer>
where
    Writer: Write,
{
    /// Creates a JSONL event sink around a writer.
    #[must_use]
    pub const fn new(writer: Writer) -> Self {
        Self { writer }
    }

    /// Returns the wrapped writer.
    #[must_use]
    pub fn into_inner(self) -> Writer {
        self.writer
    }

    /// Flushes the wrapped writer.
    pub fn flush(&mut self) -> Result<(), ObservabilitySinkError> {
        self.writer.flush()?;
        Ok(())
    }

    /// Emits one already-projected observability event.
    pub fn observe_event(
        &mut self,
        event: &ObservabilityTraceEvent,
    ) -> Result<(), ObservabilitySinkError> {
        serde_json::to_writer(&mut self.writer, event)?;
        writeln!(self.writer)?;
        Ok(())
    }
}

impl<Record, Writer> ObservabilitySink<Record> for JsonlEventObservabilitySink<Writer>
where
    Record: ObservabilityProjection + Serialize,
    Writer: Write,
{
    fn observe(&mut self, record: &Record) -> Result<(), ObservabilitySinkError> {
        self.observe_event(&record.trace_event())
    }
}

/// Streaming sink for compact human-readable log lines.
pub struct CompactLogObservabilitySink<Writer> {
    writer: Writer,
}

impl<Writer> CompactLogObservabilitySink<Writer>
where
    Writer: Write,
{
    /// Creates a compact log sink around a writer.
    #[must_use]
    pub const fn new(writer: Writer) -> Self {
        Self { writer }
    }

    /// Returns the wrapped writer.
    #[must_use]
    pub fn into_inner(self) -> Writer {
        self.writer
    }

    /// Flushes the wrapped writer.
    pub fn flush(&mut self) -> Result<(), ObservabilitySinkError> {
        self.writer.flush()?;
        Ok(())
    }

    /// Emits one already-projected observability event as compact text.
    pub fn observe_event(
        &mut self,
        event: &ObservabilityTraceEvent,
    ) -> Result<(), ObservabilitySinkError> {
        write_log_line(&mut self.writer, &event.to_log_line())?;
        Ok(())
    }
}

impl<Record, Writer> ObservabilitySink<Record> for CompactLogObservabilitySink<Writer>
where
    Record: ObservabilityProjection + Serialize,
    Writer: Write,
{
    fn observe(&mut self, record: &Record) -> Result<(), ObservabilitySinkError> {
        self.observe_event(&record.trace_event())
    }
}

/// Feature-gated mirror into the `tracing` ecosystem.
#[cfg(feature = "tracing")]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TracingObservabilitySink;

#[cfg(feature = "tracing")]
impl<Record> ObservabilitySink<Record> for TracingObservabilitySink
where
    Record: ObservabilityProjection + Serialize,
{
    fn observe(&mut self, record: &Record) -> Result<(), ObservabilitySinkError> {
        if !tracing::enabled!(target: "constraint_solver::observability", tracing::Level::INFO) {
            return Ok(());
        }
        emit_tracing_event(&record.trace_event());
        Ok(())
    }
}

/// Emits one typed event through the `tracing` facade.
#[cfg(feature = "tracing")]
#[expect(
    clippy::too_many_lines,
    reason = "tracing macro lists stable observability fields explicitly"
)]
pub fn emit_tracing_event(event: &ObservabilityTraceEvent) {
    if !tracing::enabled!(target: "constraint_solver::observability", tracing::Level::INFO) {
        return;
    }
    let manifest_row = event
        .span
        .manifest_row
        .as_ref()
        .map_or("", crate::ModelSourceId::as_str);
    let candidate_id = event
        .span
        .candidate_id
        .as_ref()
        .map_or("", crate::RepairCandidateId::as_str);
    let backend = event.span.backend.as_deref().unwrap_or("");
    let iteration = event.span.iteration.unwrap_or_default();
    let iteration_present = event.span.iteration.is_some();
    let fields = field_pairs(&event.fields);
    let trace_fields = TraceFieldValues::from_fields(&event.fields);
    tracing::info!(
        target: "constraint_solver::observability",
        event_name = event.event_name.label(),
        phase = event.span.phase.label(),
        backend,
        model_id = event.span.model_id.as_str(),
        seed = event.span.seed,
        run_tier = event.span.run_tier.label(),
        manifest_row,
        iteration,
        iteration_present,
        candidate_id,
        source_model = trace_fields.source_model.as_str(),
        fixture = trace_fields.fixture.as_str(),
        target = trace_fields.target.as_str(),
        status = trace_fields.status.as_str(),
        proof_status = trace_fields.proof_status.as_str(),
        repair_status = trace_fields.repair_status.as_str(),
        acceptance_decision = trace_fields.acceptance_decision.as_str(),
        memory_decision = trace_fields.memory_decision.as_str(),
        improvement = trace_fields.improvement.as_str(),
        stagnation = trace_fields.stagnation.as_str(),
        target_free_entities = trace_fields.target_free_entities.as_str(),
        destroy_severity = trace_fields.destroy_severity.as_str(),
        difficulty_size_direction = trace_fields.difficulty_size_direction.as_str(),
        difficulty_severity_direction = trace_fields.difficulty_severity_direction.as_str(),
        repair_budget_bump = trace_fields.repair_budget_bump.as_str(),
        difficulty_reason_count = trace_fields.difficulty_reason_count.as_str(),
        difficulty_reason = trace_fields.difficulty_reason.as_str(),
        candidate_count = trace_fields.candidate_count.as_str(),
        sampled_neighborhood_count = trace_fields.sampled_neighborhood_count.as_str(),
        selected_neighborhood_count = trace_fields.selected_neighborhood_count.as_str(),
        rejected_neighborhood_count = trace_fields.rejected_neighborhood_count.as_str(),
        selected_neighborhood_sample_id = trace_fields.selected_neighborhood_sample_id.as_str(),
        controller_observation_id = trace_fields.controller_observation_id.as_str(),
        controller_policy_id = trace_fields.controller_policy_id.as_str(),
        operator_id = trace_fields.operator_id.as_str(),
        action_set_fingerprint = trace_fields.action_set_fingerprint.as_str(),
        eligible_action_count = trace_fields.eligible_action_count.as_str(),
        ineligible_action_count = trace_fields.ineligible_action_count.as_str(),
        selected_probability_per_mille = trace_fields.selected_probability_per_mille.as_str(),
        neighborhood_rank_score = trace_fields.neighborhood_rank_score.as_str(),
        requested_repair_candidate_count = trace_fields.requested_repair_candidate_count.as_str(),
        case_id = trace_fields.case_id.as_str(),
        coverage_status = trace_fields.coverage_status.as_str(),
        terminal_state = trace_fields.terminal_state.as_str(),
        expected_status = trace_fields.expected_status.as_str(),
        observed_status = trace_fields.observed_status.as_str(),
        seed_control = trace_fields.seed_control.as_str(),
        timeout_ms = trace_fields.timeout_ms.as_str(),
        elapsed_ms = trace_fields.elapsed_ms.as_str(),
        checker_status = trace_fields.checker_status.as_str(),
        rejection_reason = trace_fields.rejection_reason.as_str(),
        neighborhood = trace_fields.neighborhood.as_str(),
        selected = trace_fields.selected.as_str(),
        assignment_fingerprint = trace_fields.assignment_fingerprint.as_str(),
        repair_pool_rank = trace_fields.repair_pool_rank.as_str(),
        search_event_kind = trace_fields.search_event_kind.as_str(),
        move_key = trace_fields.move_key.as_str(),
        score_observation = ?trace_fields.score_observation,
        score_schema = ?trace_fields.score_schema,
        score_role = ?trace_fields.score_role,
        score_schema_version = ?trace_fields.score_schema_version,
        score_evaluation_status = ?trace_fields.score_evaluation_status,
        score_level_id = ?trace_fields.score_level_id,
        score_level_value = ?trace_fields.score_level_value,
        final_state_policy = trace_fields.final_state_policy.as_str(),
        snapshot_status = trace_fields.snapshot_status.as_str(),
        final_state_outcome = trace_fields.final_state_outcome.as_str(),
        dirty_region_count = trace_fields.dirty_region_count.as_str(),
        archive_status = trace_fields.archive_status.as_str(),
        archive_event = trace_fields.archive_event.as_str(),
        archive_size = trace_fields.archive_size.as_str(),
        archive_capacity = trace_fields.archive_capacity.as_str(),
        archive_insertion_policy = trace_fields.archive_insertion_policy.as_str(),
        archive_selection_policy = trace_fields.archive_selection_policy.as_str(),
        archive_retention_mode = trace_fields.archive_retention_mode.as_str(),
        archive_restart_kind = trace_fields.archive_restart_kind.as_str(),
        archive_restore_outcome = trace_fields.archive_restore_outcome.as_str(),
        state_fingerprint = trace_fields.state_fingerprint.as_str(),
        source_iteration = trace_fields.source_iteration.as_str(),
        non_improving_iterations = trace_fields.non_improving_iterations.as_str(),
        rng_stream = trace_fields.rng_stream.as_str(),
        note = trace_fields.note.as_str(),
        fields = fields.as_str(),
        "constraint solver observability event"
    );
}
