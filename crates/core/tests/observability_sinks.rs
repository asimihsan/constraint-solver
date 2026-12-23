// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::expect_used,
    reason = "Integration tests should fail loudly when sink setup or parsing breaks."
)]

//! Runtime observability sink integration tests.

use std::io;

use constraint_solver_core::{
    CollectingObservabilitySink, CompactLogObservabilitySink, JsonlEventObservabilitySink, MoveKey,
    NoopObservabilitySink, OBSERVABILITY_TRACE_EVENT_SCHEMA_VERSION, ObservabilityEventName,
    ObservabilityField, ObservabilityFieldKey, ObservabilityFieldValue, ObservabilityPhase,
    ObservabilityProjection, ObservabilitySink as _, ObservabilitySpan, ObservabilityTraceEvent,
    RegionKey, RunMetadata, RunTier, SearchEventObservabilityRecord,
    telemetry::{TRACE_EVENT_SCHEMA_VERSION, TraceEvent, TraceEventKind},
};
#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
struct TestRecord {
    case_id: &'static str,
}

impl ObservabilityProjection for TestRecord {
    fn trace_event(&self) -> ObservabilityTraceEvent {
        let run = RunMetadata::new("sink-family", self.case_id, "sink-case", 42, RunTier::Quick)
            .with_manifest_row(self.case_id)
            .with_command("cargo test --test observability_sinks");
        ObservabilityTraceEvent::new(
            ObservabilityEventName::Benchmark,
            ObservabilitySpan::new(ObservabilityPhase::Benchmark, &run).with_backend("small"),
            vec![
                ObservabilityField::new(
                    ObservabilityFieldKey::CaseId,
                    ObservabilityFieldValue::Text(self.case_id.to_owned()),
                ),
                ObservabilityField::new(
                    ObservabilityFieldKey::CheckerStatus,
                    ObservabilityFieldValue::Text("valid".to_owned()),
                ),
            ],
        )
    }
}

#[test]
fn collecting_noop_jsonl_and_compact_log_sinks_share_projection() {
    let record = TestRecord {
        case_id: "sink-case",
    };
    let mut noop = NoopObservabilitySink;
    noop.observe(&record).expect("noop sink should not fail");

    let mut collecting = CollectingObservabilitySink::default();
    collecting
        .observe(&record)
        .expect("collecting sink should not fail");
    assert_eq!(
        collecting.trace_events()[0].event_name,
        ObservabilityEventName::Benchmark
    );
    assert!(
        collecting.log_lines()[0]
            .to_text()
            .contains("case-id=sink-case"),
        "compact log should include typed field labels"
    );

    let mut jsonl_sink = JsonlEventObservabilitySink::new(Vec::new());
    jsonl_sink
        .observe(&record)
        .expect("jsonl sink should not fail");
    let jsonl = String::from_utf8(jsonl_sink.into_inner()).expect("jsonl should be UTF-8");
    let event: Value = serde_json::from_str(jsonl.trim()).expect("jsonl row should parse");
    assert_eq!(event["span"]["seed"], 42_u64);
    assert_eq!(
        event["schema_version"],
        OBSERVABILITY_TRACE_EVENT_SCHEMA_VERSION
    );
    assert_eq!(event["span"]["model_id"], "sink-case");
    assert!(
        event["span"].get("model_hash").is_none(),
        "the removed opaque model-hash field must not remain as a compatibility alias"
    );
    assert_eq!(event["fields"][0]["key"], "case-id");

    let mut log_sink = CompactLogObservabilitySink::new(Vec::new());
    log_sink
        .observe(&record)
        .expect("compact log sink should not fail");
    let log = String::from_utf8(log_sink.into_inner()).expect("log should be UTF-8");
    assert!(log.contains("benchmark phase=benchmark"));
    assert!(log.contains("checker-status=valid"));
}

#[test]
fn trace_event_jsonl_shape_is_deterministic_and_rejects_stale_schema() {
    let record = TestRecord {
        case_id: "shape-case",
    };
    let event = record.trace_event();
    let first = serde_json::to_vec(&event).expect("trace event should serialize");
    let second = serde_json::to_vec(&event).expect("trace event should serialize twice");
    assert_eq!(
        first, second,
        "trace-event JSONL bytes should be deterministic"
    );
    let mut stale: Value = serde_json::from_slice(&first).expect("trace event JSON");
    stale["schema_version"] = Value::from(OBSERVABILITY_TRACE_EVENT_SCHEMA_VERSION - 1);
    let error = constraint_solver_core::ObservabilityTraceEvent::from_json(
        &serde_json::to_vec(&stale).expect("stale trace event JSON"),
    )
    .expect_err("stale trace-event envelopes must be rejected");
    assert!(
        error
            .to_string()
            .contains("unsupported observability trace-event schema version")
    );
}

#[test]
fn trace_event_constructor_emits_current_schema_version() {
    let event = TraceEvent::new(3, TraceEventKind::MoveRejected);
    assert_eq!(event.schema_version, TRACE_EVENT_SCHEMA_VERSION);
}

#[test]
fn sink_write_failures_are_reported() {
    let record = TestRecord {
        case_id: "sink-case",
    };
    let mut sink = CompactLogObservabilitySink::new(FailingWriter);

    let error = sink
        .observe(&record)
        .expect_err("write failure should be reported");

    assert!(
        error
            .to_string()
            .contains("observability sink write failed"),
        "sink errors should be typed and visible"
    );
}

#[test]
fn search_trace_events_can_use_runtime_sinks() {
    let run = RunMetadata::new(
        "local-search",
        "two-opt-small",
        "two-opt-small-candidate",
        7,
        RunTier::Dev,
    );
    let event = TraceEvent::new(3, TraceEventKind::MoveRejected)
        .with_move_key(MoveKey::from("move:swap-1-2"))
        .with_score(normalized_score(1, 9))
        .with_dirty_regions(vec![RegionKey::from("region:route-a")])
        .with_note("candidate was not improving");
    let record = SearchEventObservabilityRecord::from_trace_event(run, &event);

    let mut jsonl_sink = JsonlEventObservabilitySink::new(Vec::new());
    jsonl_sink
        .observe(&record)
        .expect("search record should serialize through JSONL sink");
    let jsonl = String::from_utf8(jsonl_sink.into_inner()).expect("jsonl should be UTF-8");
    let json_row: Value = serde_json::from_str(jsonl.trim()).expect("jsonl row should parse");
    assert_eq!(json_row["event_name"], "search");
    assert_eq!(json_row["span"]["iteration"], 3_u64);
    assert!(jsonl.contains("\"search-event-kind\""));
    assert!(jsonl.contains("move-rejected"));
    assert!(jsonl.contains("score-schema"));
    assert!(jsonl.contains("score-level-value"));
    assert!(jsonl.contains("model_feasible"));

    let mut log_sink = CompactLogObservabilitySink::new(Vec::new());
    log_sink
        .observe(&record)
        .expect("search record should render through log sink");
    let log = String::from_utf8(log_sink.into_inner()).expect("log should be UTF-8");
    assert!(log.contains("search phase=search"));
    assert!(log.contains("move-key=move:swap-1-2"));
    assert!(log.contains("score-level-id=hard"));
    assert!(log.contains("score-level-value=1"));
    assert!(log.contains("dirty-region-count=1"));
}

struct FailingWriter;

impl io::Write for FailingWriter {
    fn write(&mut self, _buffer: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("intentional sink failure"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(feature = "tracing")]
#[test]
fn tracing_sink_uses_callers_subscriber() {
    use constraint_solver_core::TracingObservabilitySink;

    let record = TestRecord {
        case_id: "sink-case",
    };
    let writer = SharedWriter::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(writer.clone())
        .without_time()
        .with_ansi(false)
        .finish();

    tracing::subscriber::with_default(subscriber, || {
        let mut sink = TracingObservabilitySink;
        sink.observe(&record)
            .expect("tracing sink should emit through caller subscriber");
    });

    let output = writer.text();
    assert!(output.contains("constraint solver observability event"));
    assert!(output.contains("event_name"));
    assert!(output.contains("benchmark"));
    assert!(output.contains("model_id"));
    assert!(output.contains("sink-case"));
    assert!(output.contains("case-id=sink-case"));
    assert!(output.contains("checker-status=valid"));
}

#[cfg(feature = "tracing")]
#[derive(Clone, Default)]
struct SharedWriter {
    buffer: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
}

#[cfg(feature = "tracing")]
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

#[cfg(feature = "tracing")]
struct SharedWriterGuard {
    buffer: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
}

#[cfg(feature = "tracing")]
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

#[cfg(feature = "tracing")]
impl<'writer> tracing_subscriber::fmt::MakeWriter<'writer> for SharedWriter {
    type Writer = SharedWriterGuard;

    fn make_writer(&'writer self) -> Self::Writer {
        SharedWriterGuard {
            buffer: std::sync::Arc::clone(&self.buffer),
        }
    }
}
