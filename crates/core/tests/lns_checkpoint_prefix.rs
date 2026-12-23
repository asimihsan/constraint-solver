// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Checkpointed runs are exact prefixes of the full-horizon run.

#![allow(
    clippy::expect_used,
    reason = "Deterministic fixture helpers require successful LNS setup before prefix assertions."
)]

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use constraint_solver_core::{
    CpAssignment, EntityId, LNS_ITERATION_REPORT_SCHEMA_VERSION, LNS_REPORT_SCHEMA_VERSION,
    LnsOptions, LnsProblem, Neighborhood, NeighborhoodFeedback, NeighborhoodSelector,
    RepairAssignment, RepairEvidence, SCORE_DELTA_SCHEMA_VERSION, SEARCH_BUDGET_SCHEMA_VERSION,
    ScoreDelta, StopReason, ViolationKey, ViolationSummary,
    repair::{
        RepairBackend, RepairBackendBatchAdapter, RepairCapabilities, RepairResult,
        RepairSubproblem,
    },
    run_lns,
};

const FOCUS: &str = "entity:focus";
const TARGET: i64 = 10;

/// Deterministic value proposed at each iteration: a mix of improvements,
/// plateaus, and regressions so acceptance decisions vary across the run.
const SCRIPT: [i64; 8] = [8, 12, 9, 9, 14, 7, 11, 10];

#[derive(Clone, Debug, Eq, PartialEq)]
struct WalkProblem {
    value: i64,
}

struct WalkUndo {
    value: i64,
}

impl LnsProblem for WalkProblem {
    type RepairUndo = WalkUndo;
    type StateSnapshot = constraint_solver_core::NoLnsStateSnapshot;

    fn fixture_name(&self) -> &str {
        "checkpoint-walk"
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        normalized_score((self.value - TARGET).abs(), 0)
    }

    fn apply_repair_assignment(
        &mut self,
        context: constraint_solver_core::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
        let assignment = context.assignment;
        let undo = WalkUndo { value: self.value };
        if let RepairAssignment::FiniteDomain(repair_assignment) = assignment
            && let Some(value) = repair_assignment.get(FOCUS)
        {
            self.value = value;
        }
        undo
    }

    fn undo_repair_assignment(&mut self, undo: Self::RepairUndo) {
        self.value = undo.value;
    }

    fn top_violations(&self, limit: usize) -> Vec<ViolationSummary> {
        let mut violations = Vec::new();
        if self.value != TARGET {
            violations.push(ViolationSummary::new(
                ViolationKey::from("off-target"),
                (self.value - TARGET).abs(),
                "value is off target",
            ));
        }
        violations.truncate(limit);
        violations
    }
}

/// Emits one neighborhood per iteration and records every feedback the
/// engine delivers, including the horizon-derived budget fields.
#[derive(Default)]
struct RecordingSelector {
    feedbacks: Vec<NeighborhoodFeedback>,
}

impl NeighborhoodSelector<WalkProblem> for RecordingSelector {
    fn select(
        &mut self,
        _problem: &WalkProblem,
        iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        Some(
            Neighborhood::new(format!("step:{iteration}"), vec![EntityId::from(FOCUS)])
                .with_reason("scripted walk step"),
        )
    }

    fn feedback(&mut self, feedback: &NeighborhoodFeedback) {
        self.feedbacks.push(feedback.clone());
    }
}

/// Proposes the scripted value for the iteration encoded in the
/// neighborhood name.
struct ScriptedWalkBackend;

impl RepairBackend for ScriptedWalkBackend {
    fn backend_slot(&self) -> constraint_solver_model::BackendSlot {
        constraint_solver_model::BackendSlot::new(22)
    }
    fn backend_name(&self) -> &'static str {
        "scripted-walk"
    }

    fn capabilities(&self) -> RepairCapabilities {
        RepairCapabilities {
            finite_domain_variables: true,
            hard_constraints: true,
            weighted_objective: true,
            evidence: true,
            deterministic_limits: true,
            ..RepairCapabilities::default()
        }
    }

    fn repair(&self, subproblem: &RepairSubproblem) -> RepairResult {
        let iteration: usize = subproblem
            .name
            .strip_prefix("step:")
            .and_then(|index| index.parse().ok())
            .unwrap_or_default();
        let proposed = SCRIPT.get(iteration).copied().unwrap_or(TARGET);
        let mut assignment = CpAssignment::default();
        for entity in &subproblem.free_entities {
            assignment.insert(entity.clone(), proposed);
        }
        RepairResult::Repaired {
            evidence: vec![RepairEvidence::backend_diagnostic(format!(
                "scripted:{}",
                subproblem.name
            ))],
            assignment: RepairAssignment::FiniteDomain(assignment),
            score_estimate: None,
        }
    }
}

struct WalkRun {
    report: constraint_solver_core::LnsReport,
    feedbacks: Vec<NeighborhoodFeedback>,
}

fn run_walk(options: LnsOptions) -> WalkRun {
    let mut problem = WalkProblem { value: 0 };
    let mut selector = RecordingSelector::default();
    let backend = ScriptedWalkBackend;
    let report = run_lns(
        &mut problem,
        &mut selector,
        &RepairBackendBatchAdapter::new(&backend),
        options,
    )
    .expect("LNS run should succeed");
    WalkRun {
        report,
        feedbacks: selector.feedbacks,
    }
}

const HORIZON: u64 = 8;
const HORIZON_LEN: usize = 8;
const SEED: u64 = 5;

#[test]
fn checkpointed_runs_are_exact_prefixes_of_the_full_horizon_run() {
    let full = run_walk(LnsOptions::synthetic(SEED, HORIZON));
    assert_eq!(full.report.schema_version, LNS_REPORT_SCHEMA_VERSION);
    assert!(
        full.report
            .iterations
            .iter()
            .all(|iteration| iteration.schema_version == LNS_ITERATION_REPORT_SCHEMA_VERSION)
    );
    assert_eq!(full.report.stop_reason, StopReason::IterationLimit);
    assert_eq!(full.report.iterations.len(), HORIZON_LEN);

    for (checkpoint, count) in [(1_u64, 1_usize), (4, 4)] {
        let partial =
            run_walk(LnsOptions::synthetic(SEED, HORIZON).with_checkpoint_iterations(checkpoint));
        assert_eq!(
            partial.report.stop_reason,
            StopReason::CheckpointReached,
            "checkpoint {checkpoint}"
        );
        assert_eq!(partial.report.iterations.len(), count);
        assert_eq!(
            partial.report.iterations,
            full.report.iterations[..count].to_vec(),
            "iteration reports must be decision-for-decision identical"
        );
        assert_eq!(
            partial.feedbacks,
            full.feedbacks[..count].to_vec(),
            "selector feedback (including budget/remaining) must match the horizon run"
        );
    }
}

#[test]
fn checked_score_delta_serialization_is_explicitly_versioned() {
    let delta = ScoreDelta::between(&normalized_score(2, 3), &normalized_score(1, 5))
        .expect("matching score schemas");
    let value = serde_json::to_value(&delta).expect("serialize checked score delta");

    assert_eq!(delta.schema_version, SCORE_DELTA_SCHEMA_VERSION);
    assert_eq!(
        value["schema_version"],
        serde_json::json!(SCORE_DELTA_SCHEMA_VERSION)
    );
    assert!(value.get("schema").is_some());
    assert_eq!(value["values"], serde_json::json!([-1_i64, 2_i64]));
}

#[test]
fn checkpoint_at_or_above_the_horizon_runs_the_full_horizon() {
    let full = run_walk(LnsOptions::synthetic(SEED, HORIZON));
    let saturated =
        run_walk(LnsOptions::synthetic(SEED, HORIZON).with_checkpoint_iterations(HORIZON + 3));
    assert_eq!(saturated.report.stop_reason, StopReason::IterationLimit);
    assert_eq!(saturated.report.iterations, full.report.iterations);
}

#[test]
fn lowering_the_horizon_instead_of_checkpointing_leaks_budget_into_feedback() {
    let checkpoint = 4_u64;
    let checkpoint_len = 4_usize;
    let full = run_walk(LnsOptions::synthetic(SEED, HORIZON));
    let shrunk = run_walk(LnsOptions::synthetic(SEED, checkpoint));
    let full_remaining: Vec<u64> = full.feedbacks[..checkpoint_len]
        .iter()
        .map(|feedback| feedback.remaining_iterations)
        .collect();
    let shrunk_remaining: Vec<u64> = shrunk
        .feedbacks
        .iter()
        .map(|feedback| feedback.remaining_iterations)
        .collect();
    assert_ne!(
        full_remaining, shrunk_remaining,
        "shrinking max_iterations changes horizon-derived feedback; the checkpoint exists so it does not"
    );
}

#[test]
fn checkpoint_stop_reason_and_budget_round_trip_through_serde() {
    let options = LnsOptions::synthetic(SEED, HORIZON).with_checkpoint_iterations(4);
    let encoded_options = serde_json::to_string(&options).expect("options serialize");
    let decoded_options: LnsOptions =
        serde_json::from_str(&encoded_options).expect("options deserialize");
    assert_eq!(decoded_options, options);
    assert_eq!(decoded_options.budget.checkpoint_iterations, Some(4));
    let encoded_value = serde_json::to_value(&options.budget).expect("budget serializes");
    assert_eq!(
        encoded_value["schema_version"],
        serde_json::json!(SEARCH_BUDGET_SCHEMA_VERSION)
    );

    let reason = StopReason::CheckpointReached;
    let encoded_reason = serde_json::to_string(&reason).expect("stop reason serialize");
    let decoded_reason: StopReason =
        serde_json::from_str(&encoded_reason).expect("stop reason deserialize");
    assert_eq!(decoded_reason, reason);
}
