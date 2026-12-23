// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Benchmark terminal record types.

#![allow(
    clippy::field_scoped_visibility_modifiers,
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "The private CLI benchmark module shares typed JSONL DTOs across runner and summary code."
)]

use serde::{Deserialize, Serialize};

use constraint_solver_core::observability::ScoreObservation;
use constraint_solver_core::{
    CheckerStatus, ObservabilityEventName, ObservabilityField, ObservabilityFieldKey,
    ObservabilityFieldValue, ObservabilityPhase, ObservabilityProjection, ObservabilitySpan,
    ObservabilityTraceEvent, ProofStatus, RunMetadata,
};

use super::{
    manifest::{
        BenchmarkBudgetRecord, CoverageStatus, ExpectedStatus, ObjectiveSense, SeedControl,
    },
    replay::ReplayCaseReport,
};

pub(crate) const TERMINAL_SCHEMA: &str = "constraint-solver-benchmark-terminal/v1";

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct BenchmarkTerminalRecord {
    pub(crate) terminal_schema: &'static str,
    pub(crate) manifest_version: u16,
    pub(crate) run: RunMetadata,
    pub(crate) case_id: String,
    pub(crate) model_path: Option<String>,
    pub(crate) fixture_id: Option<String>,
    pub(crate) data_path: Option<String>,
    pub(crate) backend: String,
    pub(crate) backend_config: Option<String>,
    pub(crate) quality_tier: Option<String>,
    pub(crate) seed_control: SeedControl,
    pub(crate) coverage_status: CoverageStatus,
    pub(crate) terminal_state: BenchmarkTerminalState,
    pub(crate) checker: String,
    pub(crate) checker_status: CheckerStatus,
    pub(crate) oracle_id: Option<String>,
    pub(crate) proof_id: Option<String>,
    pub(crate) proof_status: ProofStatus,
    pub(crate) expected_status: ExpectedStatus,
    pub(crate) observed_status: Option<ExpectedStatus>,
    pub(crate) expected_objective: Option<i64>,
    pub(crate) observed_objective: Option<i64>,
    pub(crate) expected_bound: Option<i64>,
    pub(crate) expected_gap: Option<i64>,
    pub(crate) objective_sense: Option<ObjectiveSense>,
    pub(crate) score_before: Option<ScoreObservation>,
    pub(crate) score_after: Option<ScoreObservation>,
    pub(crate) timeout_ms: u64,
    pub(crate) budget: BenchmarkBudgetRecord,
    pub(crate) elapsed_ms: u64,
    pub(crate) time_to_first_feasible_ms: Option<u64>,
    pub(crate) time_to_best_ms: Option<u64>,
    pub(crate) deterministic_effort: Option<BenchmarkEffortRecord>,
    pub(crate) memory_bytes: Option<u64>,
    pub(crate) public_suite: Option<String>,
    pub(crate) blocked_on: Option<String>,
    pub(crate) skip_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) candidate_replay: Option<ReplayCaseReport>,
}

impl ObservabilityProjection for BenchmarkTerminalRecord {
    fn trace_event(&self) -> ObservabilityTraceEvent {
        ObservabilityTraceEvent::new(
            ObservabilityEventName::Benchmark,
            ObservabilitySpan::new(ObservabilityPhase::Benchmark, &self.run)
                .with_backend(self.backend.clone()),
            vec![
                text_field(ObservabilityFieldKey::CaseId, &self.case_id),
                text_field(ObservabilityFieldKey::Backend, &self.backend),
                text_field(
                    ObservabilityFieldKey::CoverageStatus,
                    self.coverage_status.label(),
                ),
                text_field(
                    ObservabilityFieldKey::TerminalState,
                    self.terminal_state.label(),
                ),
                text_field(
                    ObservabilityFieldKey::ExpectedStatus,
                    self.expected_status.label(),
                ),
                text_field(
                    ObservabilityFieldKey::ObservedStatus,
                    optional_status(self.observed_status),
                ),
                text_field(
                    ObservabilityFieldKey::CheckerStatus,
                    self.checker_status.label(),
                ),
                text_field(
                    ObservabilityFieldKey::ProofStatus,
                    self.proof_status.label(),
                ),
                text_field(
                    ObservabilityFieldKey::SeedControl,
                    self.seed_control.label(),
                ),
                u64_field(ObservabilityFieldKey::TimeoutMs, self.timeout_ms),
                u64_field(ObservabilityFieldKey::ElapsedMs, self.elapsed_ms),
            ],
        )
    }
}

fn text_field(key: ObservabilityFieldKey, value: impl Into<String>) -> ObservabilityField {
    ObservabilityField::new(key, ObservabilityFieldValue::Text(value.into()))
}

const fn u64_field(key: ObservabilityFieldKey, value: u64) -> ObservabilityField {
    ObservabilityField::new(key, ObservabilityFieldValue::U64(value))
}

fn optional_status(status: Option<ExpectedStatus>) -> String {
    status.map_or("none", ExpectedStatus::label).to_owned()
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct BenchmarkRunMetrics {
    pub(crate) time_to_first_feasible_ms: Option<u64>,
    pub(crate) time_to_best_ms: Option<u64>,
    pub(crate) deterministic_effort: Option<BenchmarkEffortRecord>,
    pub(crate) memory_bytes: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct BenchmarkEffortRecord {
    pub(crate) kind: BenchmarkEffortKind,
    pub(crate) count: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BenchmarkEffortKind {
    Assignments,
    Iterations,
    Repairs,
    BackendNodes,
    CheckerEvaluations,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BenchmarkTerminalState {
    CompletedChecked,
    Unchecked,
    ExpectedFailure,
    ExpectedTimeout,
    Unsupported,
    ImporterUnavailable,
    Skipped,
    StagedNotCoverage,
}

impl BenchmarkTerminalState {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::CompletedChecked => "completed_checked",
            Self::Unchecked => "unchecked",
            Self::ExpectedFailure => "expected_failure",
            Self::ExpectedTimeout => "expected_timeout",
            Self::Unsupported => "unsupported",
            Self::ImporterUnavailable => "importer_unavailable",
            Self::Skipped => "skipped",
            Self::StagedNotCoverage => "staged_not_coverage",
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct BenchmarkSummary {
    pub(crate) selected_rows: usize,
    pub(crate) solved_count: usize,
    pub(crate) valid_count: usize,
    pub(crate) optimal_or_proven_count: usize,
    pub(crate) useful_count: usize,
    pub(crate) non_coverage: BenchmarkNonCoverageCounts,
}

impl BenchmarkSummary {
    pub(crate) fn observe(&mut self, record: &BenchmarkTerminalRecord) {
        self.selected_rows += 1;
        match record.terminal_state {
            BenchmarkTerminalState::CompletedChecked => {
                let checker_valid = record.checker_status == CheckerStatus::Valid;
                self.solved_count += usize::from(checker_valid);
                self.valid_count += usize::from(checker_valid);
                self.optimal_or_proven_count += usize::from(
                    checker_valid
                        && matches!(
                            record.proof_status,
                            ProofStatus::ProvenOptimal | ProofStatus::ProvenInfeasible
                        ),
                );
                self.useful_count += usize::from(checker_valid && record.expected_gap.is_some());
            }
            BenchmarkTerminalState::Unchecked => self.non_coverage.unchecked += 1,
            BenchmarkTerminalState::ExpectedFailure => self.non_coverage.expected_failure += 1,
            BenchmarkTerminalState::ExpectedTimeout => self.non_coverage.expected_timeout += 1,
            BenchmarkTerminalState::Unsupported => self.non_coverage.unsupported += 1,
            BenchmarkTerminalState::ImporterUnavailable => {
                self.non_coverage.importer_unavailable += 1;
            }
            BenchmarkTerminalState::Skipped => self.non_coverage.skipped += 1,
            BenchmarkTerminalState::StagedNotCoverage => {
                self.non_coverage.staged_not_coverage += 1;
            }
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct BenchmarkNonCoverageCounts {
    pub(crate) unchecked: usize,
    pub(crate) expected_failure: usize,
    pub(crate) expected_timeout: usize,
    pub(crate) unsupported: usize,
    pub(crate) importer_unavailable: usize,
    pub(crate) skipped: usize,
    pub(crate) staged_not_coverage: usize,
}
