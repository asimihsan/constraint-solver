// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Synthetic report fixtures shared by LNS serde compatibility laws.

#![allow(
    clippy::expect_used,
    dead_code,
    unreachable_pub,
    reason = "path-imported test fixtures construct intentionally complete reports"
)]

use super::*;

pub fn sample_report() -> LnsReport {
    LnsReport {
        schema_version: LNS_REPORT_SCHEMA_VERSION,
        fixture: "serde-compat".to_owned(),
        seed: 7,
        budget_iterations: 1,
        evidence_kind: LnsEvidenceKind::SyntheticFixture,
        seed_score: normalized_score(0, 0),
        latest_accepted_score: normalized_score(0, 0),
        returned_score: normalized_score(0, 0),
        returned_state_origin: constraint_solver_core::LnsReturnedStateOrigin::RunStart,
        best_score: normalized_score(0, 0),
        best_origin: None,
        final_state: constraint_solver_core::LnsFinalStateReport::default(),
        archive: constraint_solver_core::LnsArchiveReport::default(),
        accepted_count: 0,
        rejected_count: 1,
        outcome: SearchOutcome::Unknown,
        stop_reason: StopReason::IterationLimit,
        top_violations: Vec::new(),
        exploration_phases: Vec::new(),
        iterations: vec![sample_iteration()],
        decision_stream: None,
        pre_lns_selections: Vec::new(),
        pre_lns_resources: None,
        terminal_selector_ineligible_iteration: None,
    }
}

pub fn sample_report_with_exploration() -> LnsReport {
    let mut report = sample_report();
    report.exploration_phases = vec![sample_exploration_phase()];
    report
}

fn sample_exploration_phase() -> LnsExplorationPhaseReport {
    LnsExplorationPhaseReport {
        phase_instance_ordinal: 0,
        phase_kind: LnsExplorationPhaseKind::Startup,
        iteration: 0,
        root_fingerprint: Some(StateFingerprint::from("root")),
        root_score: normalized_score(0, 0),
        best_so_far_before_phase: normalized_score(0, 0),
        max_sequence_depth: 1,
        operator_repeat_attempts: 2,
        non_singleton_probe_budget: 0,
        probes: vec![sample_exploration_probe()],
        selected_probe_index: None,
        decision: LnsExplorationPhaseDecision::NoAcceptedProbe,
    }
}

fn sample_exploration_probe() -> LnsExplorationProbeReport {
    LnsExplorationProbeReport {
        probe_index: 0,
        attempt_index: 0,
        sequence_key: LnsExplorationSequenceKey {
            steps: vec![LnsExplorationSequenceStepKey::new("serde-step", 0)],
        },
        sequence_depth: 1,
        committed: false,
        outcome: LnsExplorationProbeOutcome::Rejected,
        steps: vec![sample_exploration_probe_step()],
        final_score: Some(normalized_score(0, 0)),
        final_fingerprint: Some(StateFingerprint::from("probe")),
    }
}

fn sample_exploration_probe_step() -> LnsExplorationProbeStepReport {
    LnsExplorationProbeStepReport {
        best_promotion_origin: None,
        best_improved: false,
        step_index: 0,
        attempt_index: 0,
        neighborhood: Neighborhood::new("serde-step", vec![EntityId::from("entity:x")]),
        pre_repair_score: normalized_score(0, 0),
        repair_status: built_status(LnsBuiltRepairStatus::Timeout),
        accepted: false,
        acceptance: None,
        memory: None,
        candidate_count: 0,
        candidate_evaluations: Vec::new(),
        selected_candidate_id: None,
        representative_candidate_id: None,
        post_apply_score: None,
        score_delta: None,
        best_score: normalized_score(0, 0),
    }
}

fn sample_iteration() -> LnsIterationReport {
    LnsIterationReport {
        best_promotion_origin: None,
        best_improved: false,
        schema_version: LNS_ITERATION_REPORT_SCHEMA_VERSION,
        iteration: 0,
        neighborhood: Neighborhood::new("serde-neighborhood", vec![EntityId::from("entity:x")]),
        backend: "serde-backend".to_owned(),
        backend_capabilities: RepairCapabilities::default(),
        pre_repair_score: normalized_score(0, 0),
        repair_status: built_status(LnsBuiltRepairStatus::Timeout),
        backend_evidence: Vec::new(),
        failure_explanation: None,
        repair_score_estimate: None,
        post_apply_score: None,
        score_delta: None,
        score_delta_error: None,
        memory: None,
        accepted: false,
        acceptance: None,
        selected_candidate_id: None,
        representative_candidate_id: None,
        candidate_evaluations: Vec::new(),
        archive_events: Vec::new(),
        best_score: normalized_score(0, 0),
    }
}
