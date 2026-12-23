// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::panic,
    reason = "Contract tests use explicit panic branches for unexpected setup failures."
)]

//! Structured LNS observability tests.
use constraint_solver_core::{
    CandidateRejectionReason, CheckerStatus, LnsObservabilityRecords, LnsRepairStatus,
    MemoryDecision, ObservabilityEventName, ObservabilityMissingReason, ObservabilityPhase,
    ObservedValue, Ratio, RegionKey, SelectorId,
};

#[expect(dead_code, reason = "only shared focus helpers are reused here")]
#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;
#[path = "support/lns_rich_fixture.rs"]
mod lns_rich_fixture_support;
use lns_rich_fixture_support::{rich_lns_options, rich_lns_report};
#[path = "support/observability_json.rs"]
mod observability_json_support;

use observability_json_support::assert_stable_json_contains;
#[path = "support/score_projection_assertions.rs"]
mod score_projection_assertions;
use score_projection_assertions::assert_run_score_projection;

#[test]
fn lns_observability_records_iterations_candidates_and_aggregates() {
    let report = rich_lns_report();
    let options = rich_lns_options();
    let records = LnsObservabilityRecords::from_report(&report, options);

    assert_run_summary(&records);
    assert_iteration(&records);
    assert_archive_records(&records);
    assert_candidate_records(&records);
    assert_trace_log_projection(&records);
    assert_deterministic_json(&records);
}

fn assert_run_summary(records: &LnsObservabilityRecords) {
    assert_eq!(
        records.run_summary.event_name,
        ObservabilityEventName::LnsRunSummary,
        "run row should use the stable LNS summary event"
    );
    assert_eq!(
        records.run_summary.span.phase,
        ObservabilityPhase::Benchmark,
        "run row should be benchmark scoped"
    );
    assert_eq!(
        records.run_summary.aggregates.repair_feasibility_rate,
        ObservedValue::reported(Ratio::new(1, 1)),
        "one iteration should have a repaired batch"
    );
    assert_eq!(
        records.run_summary.aggregates.neighborhood_hit_rate,
        ObservedValue::reported(Ratio::new(1, 1)),
        "one iteration should select a candidate"
    );
    assert_eq!(
        records.run_summary.aggregates.accepted_improvement_rate,
        ObservedValue::reported(Ratio::new(1, 1)),
        "one iteration should accept an improving candidate"
    );
    assert_eq!(
        records.run_summary.aggregates.objective_outcome,
        constraint_solver_core::observability::ObjectiveOutcome::Improved,
        "run summary should report the categorical objective outcome"
    );
    assert_eq!(
        records.run_summary.latest_accepted_score, records.run_summary.returned_score,
        "default LNS runs should return the latest accepted state"
    );
    assert_eq!(
        records.run_summary.final_state.outcome,
        constraint_solver_core::LnsFinalStateOutcome::LatestAccepted,
        "run summary should preserve typed final-state outcome"
    );
    assert_eq!(
        records.run_summary.archive.status,
        constraint_solver_core::LnsArchiveStatus::Enabled,
        "run summary should preserve archive status"
    );
    assert!(
        matches!(
            records.run_summary.layout.time_to_first_valid_layout_ms,
            ObservedValue::Unavailable {
                reason: ObservabilityMissingReason::NotMeasured
            }
        ),
        "layout time hook should be typed unavailable"
    );
}

fn assert_iteration(records: &LnsObservabilityRecords) {
    assert_eq!(records.iterations.len(), 1, "expected one iteration row");
    let iteration = &records.iterations[0];
    assert_eq!(
        iteration.event_name,
        ObservabilityEventName::LnsIteration,
        "iteration row should use the stable event name"
    );
    assert_eq!(
        iteration.span.phase,
        ObservabilityPhase::LnsIteration,
        "iteration span should use the LNS iteration phase"
    );
    assert_eq!(
        iteration.selector_id.as_ref().map(SelectorId::as_str),
        Some("rich-selector"),
        "selector ID should be preserved"
    );
    let LnsRepairStatus::Built { scope, .. } = &iteration.subproblem_status else {
        panic!("built iteration should retain its exact repair scope");
    };
    assert_eq!(
        scope.free_entities().len(),
        1,
        "validated scope should retain the actual free count"
    );
    assert_eq!(
        scope.frozen_entities().len(),
        1,
        "validated scope should retain the actual frozen count"
    );
    assert_eq!(
        iteration.dirty_regions,
        vec![RegionKey::from("region:focus")],
        "dirty regions should be preserved"
    );
    assert!(
        matches!(
            iteration.repair_mode,
            ObservedValue::Unavailable {
                reason: ObservabilityMissingReason::NotCapturedInReport
            }
        ),
        "repair mode should expose the current report gap"
    );
    assert!(
        matches!(
            iteration.subproblem_status,
            LnsRepairStatus::Built {
                outcome: constraint_solver_core::LnsBuiltRepairStatus::Repaired,
                ..
            }
        ),
        "subproblem status should come from the LNS report"
    );
    assert_eq!(
        iteration.memory_decision,
        MemoryDecision::Rejected,
        "iteration memory should notice the tabu candidate"
    );
    assert!(
        iteration.improvement,
        "selected candidate should improve score"
    );
    assert!(
        !iteration.stagnation,
        "improving iteration should not stagnate"
    );
}

fn assert_archive_records(records: &LnsObservabilityRecords) {
    assert_eq!(records.archives.len(), 1, "expected one archive row");
    let archive = &records.archives[0];
    assert_eq!(
        archive.event_name,
        ObservabilityEventName::LnsArchive,
        "archive row should use the stable event name"
    );
    assert_eq!(
        archive.span.phase,
        ObservabilityPhase::LnsArchive,
        "archive span should use the LNS archive phase"
    );
    assert_eq!(
        archive.event_kind,
        constraint_solver_core::LnsArchiveEventKind::Inserted,
        "accepted coherent state should be inserted into the archive"
    );
    assert_eq!(
        archive.archive_status,
        constraint_solver_core::LnsArchiveStatus::Enabled,
        "archive row should preserve aggregate archive status"
    );
    assert_eq!(
        archive
            .fingerprint
            .as_ref()
            .map(constraint_solver_core::StateFingerprint::as_str),
        Some("focus:0"),
        "archive row should expose the complete-state fingerprint join key"
    );
    assert_eq!(
        archive.archive_size, 1,
        "archive row should report the post-insertion archive size"
    );
}

fn assert_candidate_records(records: &LnsObservabilityRecords) {
    assert_eq!(records.candidates.len(), 2, "expected two candidate rows");
    let tabu = candidate_record(records, "candidate:tabu");
    assert_eq!(
        tabu.rejection_reason(),
        Some(CandidateRejectionReason::Memory),
        "tabu candidate should carry a memory rejection reason"
    );
    assert_eq!(
        tabu.memory_decision(),
        MemoryDecision::Rejected,
        "tabu candidate should record memory rejection"
    );
    assert_eq!(
        tabu.checker_status,
        CheckerStatus::Invalid { failure_count: 1 },
        "tabu candidate should use its own checker status"
    );
    assert_eq!(
        tabu.repair_pool_rank, 0,
        "tabu candidate should preserve its backend repair-pool rank"
    );
    assert!(!tabu.selected(), "tabu candidate should not be selected");
    assert_eq!(
        tabu.scoped_assignment_size,
        ObservedValue::reported(1),
        "scoped assignment size should come from candidate evaluation"
    );
    let viable = candidate_record(records, "candidate:viable");
    assert!(viable.selected(), "viable candidate should be selected");
    assert_eq!(
        viable.checker_status,
        CheckerStatus::Valid,
        "viable candidate should use a distinct checker status"
    );
    assert_eq!(
        viable.repair_pool_rank, 1,
        "viable candidate should preserve its backend repair-pool rank"
    );
    assert_ne!(
        tabu.assignment_fingerprint, viable.assignment_fingerprint,
        "candidate observability should expose per-assignment join keys"
    );
    assert!(
        viable
            .assignment_fingerprint
            .as_str()
            .contains("entity:focus"),
        "assignment fingerprint should remain inspectable in observability records"
    );
    assert_eq!(
        viable.rejection_reason(),
        None,
        "selected candidate should not carry a rejection reason"
    );
    assert_eq!(
        viable.span.phase,
        ObservabilityPhase::CandidateEvaluation,
        "candidate row should use candidate-evaluation span phase"
    );
}

fn assert_trace_log_projection(records: &LnsObservabilityRecords) {
    let trace = constraint_solver_core::ObservabilityProjection::trace_event(&records.run_summary);
    assert_eq!(
        trace.event_name,
        ObservabilityEventName::LnsRunSummary,
        "trace event should preserve typed event name"
    );
    assert!(
        trace
            .fields
            .iter()
            .any(|field| field.key == constraint_solver_core::ObservabilityFieldKey::Fixture),
        "trace event should expose typed fixture field"
    );
    assert!(
        trace.fields.iter().any(|field| {
            field.key == constraint_solver_core::ObservabilityFieldKey::FinalStatePolicy
                && field.value.label() == "last-accepted"
        }),
        "trace event should expose final-state policy"
    );
    assert_run_score_projection(&trace);
    let candidate_trace =
        constraint_solver_core::ObservabilityProjection::trace_event(&records.candidates[1]);
    assert!(
        candidate_trace.fields.iter().any(|field| {
            field.key == constraint_solver_core::ObservabilityFieldKey::RepairPoolRank
                && field.value.label() == "1"
        }),
        "candidate trace event should expose repair-pool rank"
    );
    assert!(
        candidate_trace.fields.iter().any(|field| {
            field.key == constraint_solver_core::ObservabilityFieldKey::AssignmentFingerprint
                && field.value.label().contains("entity:focus")
        }),
        "candidate trace event should expose the assignment fingerprint join key"
    );
    let archive_trace =
        constraint_solver_core::ObservabilityProjection::trace_event(&records.archives[0]);
    assert_eq!(
        archive_trace.event_name,
        ObservabilityEventName::LnsArchive,
        "archive trace event should preserve typed event name"
    );
    assert!(
        archive_trace.fields.iter().any(|field| {
            field.key == constraint_solver_core::ObservabilityFieldKey::ArchiveEvent
                && field.value.label() == "inserted"
        }),
        "archive trace event should expose archive event kind"
    );
    assert!(
        archive_trace.fields.iter().any(|field| {
            field.key == constraint_solver_core::ObservabilityFieldKey::StateFingerprint
                && field.value.label() == "focus:0"
        }),
        "archive trace event should expose complete-state fingerprint"
    );
    let log_line = constraint_solver_core::ObservabilityProjection::log_line(&records.run_summary);
    assert_eq!(
        log_line.event_name,
        ObservabilityEventName::LnsRunSummary,
        "log line should be derived from the same typed event"
    );
    assert!(
        log_line.message.contains("lns.run.summary"),
        "log line should include stable event label"
    );
    assert!(
        log_line
            .to_text()
            .contains("final-state-outcome=latest-accepted"),
        "compact log should include final-state outcome"
    );
}

fn candidate_record<'records>(
    records: &'records LnsObservabilityRecords,
    candidate_id: &str,
) -> &'records constraint_solver_core::LnsCandidateObservabilityRecord {
    let Some(record) = records
        .candidates
        .iter()
        .find(|record| record.candidate_id.as_str() == candidate_id)
    else {
        panic!("candidate record should exist");
    };
    record
}

fn assert_deterministic_json(records: &LnsObservabilityRecords) {
    assert_stable_json_contains(
        records,
        &[
            "\"event_name\":\"lns-run-summary\"",
            "\"memory_decision\":\"rejected\"",
            "\"final_state\":{\"policy\":\"last-accepted\"",
        ],
    );
}
