// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Structured observability records for solves, LNS runs, and benchmarks.
//!
//! These types are the source of truth for JSONL artifacts and tracing/logging
//! projections. They deliberately use typed missingness instead of sentinel
//! strings so unavailable backend counters, profiles, and domain hooks remain
//! machine-checkable.

#![cfg_attr(doc, doc = include_str!("docs/observability_sinks.md"))]

#[path = "observability/common.rs"]
mod common;
#[path = "observability/common_impls.rs"]
mod common_impls;
#[path = "observability/event.rs"]
mod event;
use constraint_solver_model::{BackendSlot, evidence_fragment};
#[path = "observability/field_render.rs"]
mod field_render;
#[path = "observability/lns.rs"]
mod lns;
#[path = "observability/lns_ablation.rs"]
mod lns_ablation;
#[path = "observability/projection.rs"]
mod projection;
#[path = "observability/projection_field.rs"]
mod projection_field;
#[path = "observability/score_observation.rs"]
mod score_observation;
#[path = "observability/search.rs"]
mod search;
#[path = "observability/sink.rs"]
mod sink;
#[path = "observability/solve.rs"]
pub(crate) mod solve;

pub use common::{
    CheckerStatus, ObjectiveOutcome, ObservabilityMissingReason, ObservabilitySpan, ObservedValue,
    ProfileArtifactKind, ProfileArtifactMetadata, ProfileToolSummaryField, ProofStatus, Ratio,
    RunMetadata, RunTier, RuntimeMetrics, SOLVER_VERSION,
};
pub use event::{ObservabilityEventName, ObservabilityPhase};
#[cfg(feature = "diagnostics")]
pub use evidence_fragment::DiagnosticsEnabled;
pub use evidence_fragment::{
    EvidenceContributor, EvidenceError, EvidenceFragment, EvidenceFragments, EvidenceNamespace,
};
pub use lns::{
    CandidateCheckerStatus, CandidateRejectionReason, LayoutObservabilityHooks,
    LnsAggregateMetrics, LnsArchiveObservabilityRecord, LnsCandidateObservabilityRecord,
    LnsIterationObservabilityRecord, LnsObservabilityOptions, LnsObservabilityRecord,
    LnsObservabilityRecords, LnsObservabilityRow, LnsObservabilityRows, LnsRunObservabilityRecord,
    MemoryDecision, RelationshipGraphEvidence,
};
pub use lns_ablation::{
    CompletedLnsAblationRun, LNS_ABLATION_RUN_RECORD_SCHEMA_VERSION, LnsAblationComparison,
    LnsAblationMode, LnsAblationNeighborhoodSet, LnsAblationObjectiveProjectionError,
    LnsAblationOwnedObjectiveDeltaRow, LnsAblationRunRecord, LnsAblationRunStatus,
    LnsAblationSkipReason, LnsDestroySizePolicy, LnsObjectivePoint, LnsUsefulnessMetrics,
};
pub use projection::{
    OBSERVABILITY_TRACE_EVENT_SCHEMA_VERSION, ObservabilityLogLine, ObservabilityProjection,
    ObservabilityTraceEvent,
};
pub use projection_field::{
    ObservabilityField, ObservabilityFieldKey, ObservabilityFieldValue, field,
};
pub use score_observation::{
    ObservedEvaluationStatus, SCORE_OBSERVATION_SCHEMA_VERSION, ScoreObservation,
    ScoreObservationValidationError,
};
pub use search::SearchEventObservabilityRecord;
pub use sink::{
    CollectingObservabilitySink, CompactLogObservabilitySink, JsonlEventObservabilitySink,
    NoopObservabilitySink, ObservabilitySink, ObservabilitySinkError,
};
#[cfg(feature = "tracing")]
pub use sink::{TracingObservabilitySink, emit_tracing_event};
pub use solve::SolveSummaryRecord;

pub(crate) fn backend_presentation(slot: BackendSlot) -> String {
    match slot.get() {
        0 => "small-candidate-selection".to_owned(),
        1 => "pumpkin-candidate-selection".to_owned(),
        2 => "conflict-graph-candidate-selection".to_owned(),
        3 => "small-finite-domain".to_owned(),
        _ => slot.get().to_string(),
    }
}

pub(crate) const fn backend_presentation_static(slot: BackendSlot) -> &'static str {
    match slot.get() {
        0 => "small-candidate-selection",
        1 => "pumpkin-candidate-selection",
        2 => "conflict-graph-candidate-selection",
        3 => "small-finite-domain",
        _ => "unknown-backend",
    }
}
