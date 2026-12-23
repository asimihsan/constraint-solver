// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Downstream-style observability integration tests.

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "Consumer integration tests should fail loudly when setup breaks."
)]

use std::{
    io,
    sync::{Arc, Mutex},
};

use constraint_solver_core::{
    CandidateRef, CheckerStatus, CompactLogObservabilitySink, CpSolveBudget, CpSolveStatus,
    JsonlEventObservabilitySink, ModelBuilder, ObservabilityEventName, ObservabilityFieldKey,
    ObservabilityFieldValue, ObservabilitySink as _, ObservabilityTraceEvent, RunMetadata, RunTier,
    RuntimeMetrics, SmallCandidateSelectionBackend, SolveBackendReport, SolveEvidenceLevel,
    SolveRequest, SolveSummaryRecord, TracingObservabilitySink,
    check_candidate_selection_assignment,
};

#[test]
fn consumer_can_install_tracing_subscriber_for_real_solve_observability() {
    let record = solve_candidate_model();
    let writer = SharedWriter::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(writer.clone())
        .without_time()
        .with_ansi(false)
        .finish();

    tracing::subscriber::with_default(subscriber, || {
        let mut sink = TracingObservabilitySink;
        sink.observe(&record)
            .expect("tracing sink should accept public solve summary records");
    });

    let tracing_output = writer.text();
    assert_contains(&tracing_output, "constraint solver observability event");
    assert_contains(&tracing_output, "solve.summary");
    assert_contains(&tracing_output, "small-candidate-selection");
    assert_contains(&tracing_output, "consumer-observability-candidate");
    assert_contains(&tracing_output, "consumer-observability-candidate");
    assert_contains(
        &tracing_output,
        "consumer-observability/candidate-label-route",
    );
    assert_contains(&tracing_output, "checker-status=valid");

    let mut jsonl_sink = JsonlEventObservabilitySink::new(Vec::new());
    jsonl_sink
        .observe(&record)
        .expect("JSONL sink should accept the same public record");
    let jsonl = String::from_utf8(jsonl_sink.into_inner()).expect("JSONL should be UTF-8");
    let event: ObservabilityTraceEvent =
        serde_json::from_str(jsonl.trim()).expect("JSONL event row should parse");
    assert_eq!(
        event.event_name,
        ObservabilityEventName::SolveSummary,
        "JSONL should use stable solve-summary event name"
    );
    assert_eq!(
        event.span.model_id.as_str(),
        "consumer-observability-candidate",
        "JSONL span should preserve the public readable model ID"
    );
    assert_eq!(
        event.span.backend.as_deref(),
        Some("small-candidate-selection"),
        "JSONL span should preserve backend identity"
    );
    assert_eq!(
        event.span.seed, 101_u64,
        "JSONL span should preserve deterministic run seed"
    );
    assert_eq!(
        event
            .span
            .manifest_row
            .as_ref()
            .map(constraint_solver_core::ModelSourceId::as_str),
        Some("consumer-observability/candidate-label-route"),
        "JSONL span should preserve manifest/run identity"
    );
    assert_trace_text_field(
        &event,
        ObservabilityFieldKey::Backend,
        "small-candidate-selection",
    );
    assert_trace_text_field(&event, ObservabilityFieldKey::Target, "candidate-selection");
    assert_trace_text_field(&event, ObservabilityFieldKey::CheckerStatus, "valid");
    assert_trace_text_field(
        &event,
        ObservabilityFieldKey::SourceModel,
        "consumer-observability-candidate",
    );

    let mut log_sink = CompactLogObservabilitySink::new(Vec::new());
    log_sink
        .observe(&record)
        .expect("compact log sink should accept the same public record");
    let log = String::from_utf8(log_sink.into_inner()).expect("compact log should be UTF-8");
    assert_contains(&log, "solve.summary");
    assert_contains(&log, "backend=small-candidate-selection");
    assert_contains(&log, "target=candidate-selection");
    assert_contains(&log, "checker-status=valid");
    assert_contains(&log, "source-model=consumer-observability-candidate");
}

#[test]
fn the_raw_solve_summary_requires_its_schema_and_timeline_reason() {
    use constraint_solver_core::ObservabilityProjection as _;

    let record = solve_candidate_model();
    let canonical = serde_json::to_value(&record).expect("raw solve summary serializes");
    assert_eq!(canonical["schema"], "solve-observability-v1");
    assert_eq!(
        serde_json::from_value::<SolveSummaryRecord>(canonical.clone())
            .expect("current raw solve summary decodes"),
        record
    );
    let mut unversioned = canonical.clone();
    unversioned
        .as_object_mut()
        .expect("raw fields")
        .remove("schema");
    serde_json::from_value::<SolveSummaryRecord>(unversioned)
        .expect_err("a raw solve summary without a schema must be refused");

    let mut retired_reason = canonical;
    let old_reason = ["inc", "umbent-events-unavailable"].concat();
    for key in ["time_to_first_feasible_ms", "time_to_best_ms"] {
        let reason = &mut retired_reason["runtime"][key]["unavailable"]["reason"];
        assert_eq!(*reason, "solution-timeline-unavailable");
        *reason = serde_json::json!(&old_reason);
    }
    serde_json::from_value::<SolveSummaryRecord>(retired_reason)
        .expect_err("a retired solution-timeline reason must be refused");

    let trace = serde_json::to_value(record.trace_event()).expect("projected trace serializes");
    assert_eq!(
        trace["schema_version"],
        constraint_solver_core::OBSERVABILITY_TRACE_EVENT_SCHEMA_VERSION
    );
}

fn solve_candidate_model() -> SolveSummaryRecord {
    let mut builder = ModelBuilder::new("consumer-observability-candidate");
    builder
        .add_choice_item("label:a", ["north", "south"])
        .add_choice_item("route:a", ["direct", "detour"])
        .add_exact_one("label:a")
        .add_exact_one("route:a")
        .add_forbidden_pair(
            candidate("label:a", "north"),
            candidate("route:a", "direct"),
        )
        .add_candidate_cost(
            candidate("route:a", "detour"),
            "route-detour",
            1,
            -1,
            "prefer detour for consumer observability proof fixture",
        );
    let model = builder
        .finish()
        .expect("consumer observability model should validate");

    let report = SolveRequest::candidate_selection(&model, &SmallCandidateSelectionBackend)
        .with_budget(CpSolveBudget::assignment_limit(8))
        .with_evidence_level(SolveEvidenceLevel::Full)
        .solve();
    assert_eq!(
        report.status,
        CpSolveStatus::Optimal,
        "consumer candidate workflow should prove the tiny model optimal"
    );

    let lowering = model
        .lower_to_candidate_selection_problem()
        .expect("consumer observability model should lower");
    let Some(SolveBackendReport::CandidateSelection(backend_report)) =
        report.backend_report.as_ref()
    else {
        panic!("expected candidate-selection backend report");
    };
    let assignment = backend_report
        .assignment()
        .expect("candidate-selection backend should emit an assignment");
    let check = check_candidate_selection_assignment(
        &lowering.problem,
        assignment,
        "consumer-observability-check",
    );
    assert!(check.valid, "checker failures: {:?}", check.failures);

    let run = RunMetadata::new(
        "consumer-observability",
        "candidate-label-route",
        "consumer-observability-candidate",
        101,
        RunTier::Dev,
    )
    .with_manifest_row("consumer-observability/candidate-label-route")
    .with_command("cargo test -p constraint-solver-consumer-tests");

    SolveSummaryRecord::from_report(
        &report,
        run,
        CheckerStatus::Valid,
        RuntimeMetrics::unavailable().with_wall_time_ms(3),
        Vec::new(),
    )
}

fn candidate(item: &str, candidate: &str) -> CandidateRef {
    CandidateRef::new(item, candidate)
}

#[derive(Clone, Default)]
struct SharedWriter {
    buffer: Arc<Mutex<Vec<u8>>>,
}

impl SharedWriter {
    fn text(&self) -> String {
        let bytes = self
            .buffer
            .lock()
            .expect("captured tracing buffer should not be poisoned")
            .clone();
        String::from_utf8(bytes).expect("captured tracing output should be UTF-8")
    }
}

struct SharedWriterGuard {
    buffer: Arc<Mutex<Vec<u8>>>,
}

impl io::Write for SharedWriterGuard {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.buffer
            .lock()
            .map_err(|_error| io::Error::other("captured tracing buffer poisoned"))?
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn assert_contains(haystack: &str, needle: &str) {
    assert!(
        haystack.contains(needle),
        "expected output to contain `{needle}`, got: {haystack}"
    );
}

fn assert_trace_text_field(
    event: &ObservabilityTraceEvent,
    key: ObservabilityFieldKey,
    expected_value: &str,
) {
    let expected = ObservabilityFieldValue::Text(expected_value.to_owned());
    assert!(
        event
            .fields
            .iter()
            .any(|field| { field.key == key && field.value == expected }),
        "expected JSONL fields to contain {:?}={expected_value}, got: {:?}",
        key,
        event.fields
    );
}

impl<'writer> tracing_subscriber::fmt::MakeWriter<'writer> for SharedWriter {
    type Writer = SharedWriterGuard;

    fn make_writer(&'writer self) -> Self::Writer {
        SharedWriterGuard {
            buffer: Arc::clone(&self.buffer),
        }
    }
}
