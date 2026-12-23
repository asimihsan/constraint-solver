// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS difficulty observability projection tests.

#![expect(
    clippy::expect_used,
    reason = "The fixture constructs both scores from the same fixed schema."
)]

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;
#[path = "support/lns_repair_status.rs"]
mod lns_repair_status_fixture;
use lns_repair_status_fixture::built_status;

use constraint_solver_core::{
    CompactLogObservabilitySink, EntityId, JsonlEventObservabilitySink, LnsArchiveFeedback,
    LnsBuiltRepairStatus, LnsEvidenceKind, LnsFinalStateReport, LnsIterationReport,
    LnsObservabilityOptions, LnsObservabilityRecords, LnsReport, Neighborhood,
    NeighborhoodDifficultyController, NeighborhoodFeedback, NeighborhoodOutcomeKind,
    NeighborhoodSizePolicy, ObservabilityFieldKey, ObservabilityProjection as _,
    ObservabilitySink as _, RepairCapabilities, RunMetadata, RunTier, ScoreDelta, SearchOutcome,
    StopReason, TargetSolvedRateBand,
};

fn score_delta(hard: i64, soft: i64) -> ScoreDelta {
    ScoreDelta::between(&normalized_score(0, 0), &normalized_score(hard, soft))
        .expect("matching schemas")
}

#[test]
fn lns_difficulty_projection_reaches_runtime_sinks() {
    let report = report_with_difficulty_decision();
    let records = LnsObservabilityRecords::from_report(
        &report,
        LnsObservabilityOptions::new(RunMetadata::new(
            "lns-difficulty",
            "projection",
            "hash:difficulty-projection",
            17,
            RunTier::Dev,
        )),
    );
    let iteration = &records.iterations[0];
    let trace = iteration.trace_event();

    assert_field(&trace, ObservabilityFieldKey::TargetFreeEntities, "6");
    assert_field(&trace, ObservabilityFieldKey::DestroySeverity, "heavy");
    assert_field(
        &trace,
        ObservabilityFieldKey::DifficultySizeDirection,
        "increase",
    );
    assert_field(
        &trace,
        ObservabilityFieldKey::DifficultySeverityDirection,
        "increase",
    );
    assert_field(&trace, ObservabilityFieldKey::RepairBudgetBump, "0");
    assert_field(&trace, ObservabilityFieldKey::DifficultyReasonCount, "1");
    assert_field(&trace, ObservabilityFieldKey::DifficultyReason, "rejected");

    let mut jsonl_sink = JsonlEventObservabilitySink::new(Vec::new());
    assert!(
        jsonl_sink.observe(iteration).is_ok(),
        "difficulty iteration should serialize through JSONL sink"
    );
    let jsonl = String::from_utf8_lossy(&jsonl_sink.into_inner()).into_owned();
    assert!(jsonl.contains("\"target-free-entities\""));
    assert!(jsonl.contains("\"difficulty-reason\""));
    assert!(jsonl.contains("rejected"));

    let mut log_sink = CompactLogObservabilitySink::new(Vec::new());
    assert!(
        log_sink.observe(iteration).is_ok(),
        "difficulty iteration should render through compact log sink"
    );
    let log = String::from_utf8_lossy(&log_sink.into_inner()).into_owned();
    assert!(log.contains("target-free-entities=6"));
    assert!(log.contains("destroy-severity=heavy"));
    assert!(log.contains("difficulty-reason=rejected"));
}

fn report_with_difficulty_decision() -> LnsReport {
    let size_policy = NeighborhoodSizePolicy {
        target_solved_rate: TargetSolvedRateBand::new(0, 1000),
        ..NeighborhoodSizePolicy::robust_default()
    };
    let mut controller = NeighborhoodDifficultyController::new(
        size_policy,
        constraint_solver_core::DestroySeverityPolicy::robust_default(),
    );
    let decision = controller.record_feedback(&feedback());
    LnsReport {
        schema_version: 1,
        fixture: "difficulty-projection".to_owned(),
        seed: 17,
        budget_iterations: 1,
        evidence_kind: LnsEvidenceKind::SyntheticFixture,
        seed_score: normalized_score(0, 0),
        latest_accepted_score: normalized_score(0, 0),
        returned_score: normalized_score(0, 0),
        returned_state_origin: constraint_solver_core::LnsReturnedStateOrigin::RunStart,
        best_score: normalized_score(0, 0),
        best_origin: None,
        final_state: LnsFinalStateReport::default(),
        archive: constraint_solver_core::LnsArchiveReport::default(),
        accepted_count: 0,
        rejected_count: 1,
        outcome: SearchOutcome::Unknown,
        stop_reason: StopReason::IterationLimit,
        top_violations: Vec::new(),
        exploration_phases: Vec::new(),
        iterations: vec![LnsIterationReport {
            schema_version: 1,
            iteration: 0,
            neighborhood: Neighborhood::new("difficulty-neighborhood", vec![EntityId::from("e")])
                .with_difficulty_decision(decision),
            backend: "difficulty-backend".to_owned(),
            backend_capabilities: RepairCapabilities::default(),
            pre_repair_score: normalized_score(0, 0),
            repair_status: built_status(LnsBuiltRepairStatus::Repaired),
            backend_evidence: Vec::new(),
            failure_explanation: None,
            repair_score_estimate: None,
            post_apply_score: Some(normalized_score(0, 0)),
            score_delta: Some(score_delta(0, 1)),
            score_delta_error: None,
            memory: None,
            accepted: false,
            acceptance: None,
            selected_candidate_id: None,
            representative_candidate_id: None,
            candidate_evaluations: Vec::new(),
            best_promotion_origin: None,
            best_improved: false,
            archive_events: Vec::new(),
            best_score: normalized_score(0, 0),
        }],
        decision_stream: None,
        pre_lns_selections: Vec::new(),
        pre_lns_resources: None,
        terminal_selector_ineligible_iteration: None,
    }
}

fn feedback() -> NeighborhoodFeedback {
    NeighborhoodFeedback {
        iteration: 0,
        budget_iterations: 3,
        remaining_iterations: 2,
        neighborhood: Neighborhood::new("feedback-neighborhood", vec![EntityId::from("e")]),
        outcome: NeighborhoodOutcomeKind::Rejected,
        repair_status: built_status(LnsBuiltRepairStatus::Repaired),
        pre_repair_score: normalized_score(0, 0),
        post_apply_score: Some(normalized_score(0, 1)),
        score_delta: Some(score_delta(0, 1)),
        score_delta_error: None,
        best_score: normalized_score(0, 0),
        candidate_count: 1,
        selected_candidate_id: None,
        representative_candidate_id: None,
        archive: LnsArchiveFeedback::default(),
        failure_explanation: None,
    }
}

fn assert_field(
    trace: &constraint_solver_core::ObservabilityTraceEvent,
    key: ObservabilityFieldKey,
    expected: &str,
) {
    assert!(
        trace
            .fields
            .iter()
            .any(|field| field.key == key && field.value.label() == expected),
        "trace should contain {}={expected}",
        key.label()
    );
}
