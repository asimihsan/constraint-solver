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

//! Structured solve observability tests.

use constraint_solver_core::{
    BackendSlot, BackendTarget, CandidateRef, CheckerStatus, CpSolveBudget, CpSolveStatus,
    ModelBuilder, ObservabilityEventName, ObservabilityMissingReason, ObservabilityPhase,
    ObservedValue, ProfileArtifactKind, ProfileArtifactMetadata, ProfileToolSummaryField,
    ProofStatus, RunMetadata, RunTier, RuntimeMetrics, SmallCandidateSelectionBackend,
    SmallFiniteDomainBackend, SolveBackendReport, SolveEvidenceLevel, SolveRequest,
    SolveSummaryRecord, check_candidate_selection_assignment, check_cp_assignment,
};

#[path = "support/observability_json.rs"]
mod observability_json_support;

use observability_json_support::assert_stable_json_contains;

fn candidate(item: &str, candidate: &str) -> CandidateRef {
    CandidateRef::new(item, candidate)
}

#[test]
fn exact_cp_solve_summary_is_typed_and_jsonl_deterministic() {
    let mut builder = ModelBuilder::new("observability-exact");
    builder
        .add_bounded_integer("x", 0, 2)
        .add_equals_constant("x", 1)
        .add_minimize_abs("x", 1, 1, "x-distance", "x target distance");
    let Ok(model) = builder.finish() else {
        panic!("expected exact model to validate");
    };
    let report = SolveRequest::exact_cp(&model, &SmallFiniteDomainBackend)
        .with_evidence_level(SolveEvidenceLevel::Full)
        .solve();
    assert_eq!(report.status, CpSolveStatus::Optimal);

    let Ok(lowering) = model.lower_to_cp_model() else {
        panic!("expected exact lowering to succeed");
    };
    let Some(SolveBackendReport::ExactCp(backend_report)) = report.backend_report.as_ref() else {
        panic!("expected exact backend report");
    };
    let Some(assignment) = backend_report.assignment() else {
        panic!("expected exact backend assignment");
    };
    let check = check_cp_assignment(&lowering.model, assignment, "observability-exact-check");
    assert!(check.valid, "checker failures: {:?}", check.failures);

    let run = RunMetadata::new(
        "finite-domain-cp",
        "observability-exact",
        "hash:observability-exact",
        11,
        RunTier::Dev,
    )
    .with_manifest_row("manifest:exact")
    .with_command("cargo test --test solve_observability");
    let profile = ProfileArtifactMetadata::new(
        ProfileArtifactKind::Cpu,
        "samply record",
        "small-finite-domain",
        &run,
        CheckerStatus::Valid,
        "/tmp/constraint-solver/exact-cpu.json",
    )
    .with_summary_field(ProfileToolSummaryField::new("samples", "12"));
    let record = SolveSummaryRecord::from_report(
        &report,
        run,
        CheckerStatus::Valid,
        RuntimeMetrics::unavailable()
            .with_wall_time_ms(7)
            .with_peak_memory_bytes(1024),
        vec![profile],
    );

    assert_eq!(record.event_name, ObservabilityEventName::SolveSummary);
    assert_eq!(record.event_name.label(), "solve.summary");
    assert_eq!(record.span.phase, ObservabilityPhase::Solve);
    assert_eq!(record.target, BackendTarget::FiniteDomainCp);
    assert_eq!(record.proof_status, ProofStatus::ProvenOptimal);
    assert_eq!(record.checker_status, CheckerStatus::Valid);
    assert!(matches!(record.objective, ObservedValue::Reported(_)));
    assert!(matches!(
        record.assignments_visited,
        ObservedValue::Reported(_)
    ));
    assert!(matches!(
        record.best_bound,
        ObservedValue::Unavailable {
            reason: ObservabilityMissingReason::BackendDidNotReport
        }
    ));
    assert_eq!(record.profiles.len(), 1);
    assert!(
        record.capability_evidence.iter().any(|evidence| {
            evidence.label() == format!("capabilities:{}", BackendSlot::new(3))
        })
    );
    assert_trace_log_projection(&record);
    assert_deterministic_json(&record);
}

#[test]
fn candidate_selection_solve_summary_keeps_checker_and_capability_evidence() {
    let mut builder = ModelBuilder::new("observability-candidate");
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
            "prefer detour for proof fixture",
        );
    let Ok(model) = builder.finish() else {
        panic!("expected candidate model to validate");
    };
    let report = SolveRequest::candidate_selection(&model, &SmallCandidateSelectionBackend)
        .with_budget(CpSolveBudget::assignment_limit(8))
        .with_evidence_level(SolveEvidenceLevel::Full)
        .solve();
    assert_eq!(report.status, CpSolveStatus::Optimal);

    let Ok(lowering) = model.lower_to_candidate_selection_problem() else {
        panic!("expected candidate lowering to succeed");
    };
    let Some(SolveBackendReport::CandidateSelection(backend_report)) =
        report.backend_report.as_ref()
    else {
        panic!("expected candidate backend report");
    };
    let Some(assignment) = backend_report.assignment() else {
        panic!("expected candidate backend assignment");
    };
    let check = check_candidate_selection_assignment(
        &lowering.problem,
        assignment,
        "observability-candidate-check",
    );
    assert!(check.valid, "checker failures: {:?}", check.failures);

    let record = SolveSummaryRecord::from_report(
        &report,
        RunMetadata::new(
            "candidate-selection",
            "observability-candidate",
            "hash:observability-candidate",
            17,
            RunTier::Dev,
        ),
        CheckerStatus::Valid,
        RuntimeMetrics::unavailable(),
        Vec::new(),
    );

    assert_eq!(record.target, BackendTarget::CandidateSelection);
    assert_eq!(record.backend, "small-candidate-selection");
    assert_eq!(record.proof_status, ProofStatus::ProvenOptimal);
    assert!(matches!(record.objective, ObservedValue::Reported(_)));
    assert!(
        record.capability_evidence.iter().any(|evidence| {
            evidence.label() == format!("capabilities:{}", BackendSlot::new(0))
        })
    );
    assert_deterministic_json(&record);
}

fn assert_deterministic_json(record: &SolveSummaryRecord) {
    assert_stable_json_contains(
        record,
        &[
            "\"event_name\":\"solve-summary\"",
            "\"checker_status\":\"valid\"",
        ],
    );
}

fn assert_trace_log_projection(record: &SolveSummaryRecord) {
    let trace = constraint_solver_core::ObservabilityProjection::trace_event(record);
    assert_eq!(
        trace.event_name,
        ObservabilityEventName::SolveSummary,
        "trace event should preserve solve summary event"
    );
    assert!(
        trace
            .fields
            .iter()
            .any(|field| field.key == constraint_solver_core::ObservabilityFieldKey::SourceModel),
        "trace event should expose typed source-model field"
    );
    let log_line = constraint_solver_core::ObservabilityProjection::log_line(record);
    assert_eq!(
        log_line.event_name,
        ObservabilityEventName::SolveSummary,
        "log line should be derived from the same typed event"
    );
    assert!(
        log_line.message.contains("solve.summary"),
        "log line should include stable solve event label"
    );
}
