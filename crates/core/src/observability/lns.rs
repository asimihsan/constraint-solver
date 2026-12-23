// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS observability projections.

use serde::{Deserialize, Serialize};

use crate::{
    AcceptanceOutcome, CpSolveBudget, FailureExplanation, LnsArchiveReport, LnsFinalStateReport,
    LnsIterationReport, LnsRepairStatus, LnsReport, NeighborhoodAnalysis,
    NeighborhoodDifficultyDecision, NeighborhoodExpansion, NeighborhoodSamplingDecision,
    NeighborhoodSamplingSummary, RegionKey, RepairCandidateId, RepairMode, SelectorId, SourceLabel,
};

use super::{
    CheckerStatus, ObservabilityEventName, ObservabilityMissingReason, ObservabilityPhase,
    ObservabilitySpan, ObservedValue, RunMetadata, RuntimeMetrics,
};

#[path = "lns_aggregate.rs"]
mod aggregate;
#[path = "lns_archive.rs"]
mod archive;
#[path = "lns_candidate.rs"]
mod candidate;
#[path = "lns_rows.rs"]
mod rows;

pub use aggregate::LnsAggregateMetrics;
pub use archive::LnsArchiveObservabilityRecord;
pub use candidate::LnsCandidateObservabilityRecord;
use candidate::candidate_memory_decision;
pub use rows::{LnsObservabilityRecord, LnsObservabilityRow, LnsObservabilityRows};

/// Relationship graph evidence attached to LNS observability rows.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RelationshipGraphEvidence {
    /// A graph summary was supplied.
    Analysis(NeighborhoodAnalysis),
    /// No graph summary was available.
    Missing {
        /// Machine-readable missingness reason.
        reason: ObservabilityMissingReason,
    },
}
impl RelationshipGraphEvidence {
    /// Creates missing graph evidence.
    #[must_use]
    pub const fn missing(reason: ObservabilityMissingReason) -> Self {
        Self::Missing { reason }
    }
}
/// Memory outcome category for an LNS iteration or candidate.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MemoryDecision {
    /// Memory was not consulted.
    NotChecked,
    /// Memory was consulted and did not reject the candidate.
    Passed,
    /// Repeat-state or tabu memory rejected the candidate.
    Rejected,
}

impl MemoryDecision {
    /// Stable sink-facing label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::NotChecked => "not-checked",
            Self::Passed => "passed",
            Self::Rejected => "rejected",
        }
    }
}

/// Why a candidate was not selected.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CandidateRejectionReason {
    /// Candidate was explicitly refused without a measurement.
    EvaluationRefused,
    /// Candidate was viable, but a stronger candidate was selected.
    NotSelected,
    /// Candidate source fingerprint was stale.
    StaleFingerprint,
    /// Candidate was rejected by repeat-state or tabu memory.
    Memory,
    /// Candidate was rejected by the acceptance policy.
    Acceptance,
}

impl CandidateRejectionReason {
    /// Stable sink-facing label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::EvaluationRefused => "evaluation-refused",
            Self::NotSelected => "not-selected",
            Self::StaleFingerprint => "stale-fingerprint",
            Self::Memory => "memory",
            Self::Acceptance => "acceptance",
        }
    }
}

/// Layout-oriented aggregate hooks for downstream diagram benchmarks.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LayoutObservabilityHooks {
    /// Time to first valid layout in milliseconds.
    pub time_to_first_valid_layout_ms: ObservedValue<u64>,
    /// Time to best layout in milliseconds.
    pub time_to_best_layout_ms: ObservedValue<u64>,
    /// Validity-check status.
    pub validity_check_status: CheckerStatus,
    /// Hard layout violation count.
    pub hard_layout_violation_count: ObservedValue<usize>,
}
impl LayoutObservabilityHooks {
    /// Creates hooks where layout-specific data was not measured.
    #[must_use]
    pub const fn unavailable() -> Self {
        Self {
            time_to_first_valid_layout_ms: ObservedValue::unavailable(
                ObservabilityMissingReason::NotMeasured,
            ),
            time_to_best_layout_ms: ObservedValue::unavailable(
                ObservabilityMissingReason::NotMeasured,
            ),
            validity_check_status: CheckerStatus::NotRun,
            hard_layout_violation_count: ObservedValue::unavailable(
                ObservabilityMissingReason::NotMeasured,
            ),
        }
    }
}
/// Options for projecting an LNS report into observability rows.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsObservabilityOptions {
    /// Run identity and benchmark metadata.
    pub run: RunMetadata,
    /// Per-candidate checker statuses.
    pub candidate_checker_statuses: Vec<CandidateCheckerStatus>,
    /// Relationship graph evidence.
    pub relationship_graph: RelationshipGraphEvidence,
    /// Runtime counters and timers.
    pub runtime: RuntimeMetrics,
    /// Layout-specific aggregate hooks.
    pub layout: LayoutObservabilityHooks,
}
impl LnsObservabilityOptions {
    /// Creates options with explicit missing graph/runtime/layout evidence.
    #[must_use]
    pub const fn new(run: RunMetadata) -> Self {
        Self {
            run,
            candidate_checker_statuses: Vec::new(),
            relationship_graph: RelationshipGraphEvidence::missing(
                ObservabilityMissingReason::RelationshipGraphUnavailable,
            ),
            runtime: RuntimeMetrics::unavailable(),
            layout: LayoutObservabilityHooks::unavailable(),
        }
    }

    /// Sets checker status for one candidate row.
    #[must_use]
    pub fn with_candidate_checker_status(
        mut self,
        iteration: u64,
        candidate_id: impl Into<RepairCandidateId>,
        checker_status: CheckerStatus,
    ) -> Self {
        let status = CandidateCheckerStatus::new(iteration, candidate_id, checker_status);
        self.candidate_checker_statuses.retain(|existing| {
            existing.iteration != status.iteration || existing.candidate_id != status.candidate_id
        });
        self.candidate_checker_statuses.push(status);
        self.candidate_checker_statuses.sort();
        self
    }

    pub(in crate::observability::lns) fn checker_status_for_candidate(
        &self,
        iteration: u64,
        candidate_id: &RepairCandidateId,
    ) -> CheckerStatus {
        self.candidate_checker_statuses
            .iter()
            .find(|status| status.iteration == iteration && status.candidate_id == *candidate_id)
            .map_or(CheckerStatus::NotRun, |status| status.checker_status)
    }

    /// Sets relationship graph evidence.
    #[must_use]
    pub fn with_relationship_graph(mut self, graph: RelationshipGraphEvidence) -> Self {
        self.relationship_graph = graph;
        self
    }

    /// Sets runtime metrics.
    #[must_use]
    pub const fn with_runtime(mut self, runtime: RuntimeMetrics) -> Self {
        self.runtime = runtime;
        self
    }

    /// Sets layout hooks.
    #[must_use]
    pub const fn with_layout(mut self, layout: LayoutObservabilityHooks) -> Self {
        self.layout = layout;
        self
    }
}

/// Checker status for one candidate row.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct CandidateCheckerStatus {
    /// LNS iteration number.
    pub iteration: u64,
    /// Candidate ID in the iteration.
    pub candidate_id: RepairCandidateId,
    /// Independent checker status for this candidate.
    pub checker_status: CheckerStatus,
}

impl CandidateCheckerStatus {
    /// Creates checker status evidence for one candidate row.
    #[must_use]
    pub fn new(
        iteration: u64,
        candidate_id: impl Into<RepairCandidateId>,
        checker_status: CheckerStatus,
    ) -> Self {
        Self {
            iteration,
            candidate_id: candidate_id.into(),
            checker_status,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
enum LnsObservabilityCollectionSchema {
    #[serde(rename = "lns-observability-collection-v2")]
    V1,
}

/// Complete, versioned typed observability projection for one LNS report.
#[expect(
    clippy::partial_pub_fields,
    reason = "the collection discriminator is private while its typed rows remain readable"
)]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LnsObservabilityRecords {
    schema: LnsObservabilityCollectionSchema,
    /// Aggregate run row.
    pub run_summary: LnsRunObservabilityRecord,
    /// Per-iteration rows.
    pub iterations: Vec<LnsIterationObservabilityRecord>,
    /// Per-archive-event rows.
    pub archives: Vec<LnsArchiveObservabilityRecord>,
    /// Per-candidate rows.
    pub candidates: Vec<LnsCandidateObservabilityRecord>,
}
impl LnsObservabilityRecords {
    /// Builds all LNS observability rows from a deterministic report.
    #[must_use]
    pub fn from_report(report: &LnsReport, options: LnsObservabilityOptions) -> Self {
        let run_summary = LnsRunObservabilityRecord::from_report(report, &options);
        let mut iterations = Vec::with_capacity(report.iterations.len());
        let mut archives = Vec::with_capacity(total_archive_event_count(report));
        let mut candidates = Vec::with_capacity(total_candidate_count(report));
        for iteration in &report.iterations {
            iterations.push(LnsIterationObservabilityRecord::from_iteration(
                report, iteration, &options,
            ));
            archives.extend(iteration.archive_events.iter().map(|event| {
                LnsArchiveObservabilityRecord::from_event(report, iteration, event, &options)
            }));
            candidates.extend(iteration.candidate_evaluations.iter().map(|candidate| {
                LnsCandidateObservabilityRecord::from_candidate(
                    report, iteration, candidate, &options,
                )
            }));
        }
        Self {
            schema: LnsObservabilityCollectionSchema::V1,
            run_summary,
            iterations,
            archives,
            candidates,
        }
    }
}
/// JSONL-friendly aggregate row for one LNS run.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsRunObservabilityRecord {
    /// Stable event name.
    pub event_name: ObservabilityEventName,
    /// Stable span fields for trace/log projections.
    pub span: ObservabilitySpan,
    /// Run identity and benchmark metadata.
    pub run: RunMetadata,
    /// Fixture or scenario name.
    pub fixture: String,
    /// Iteration budget.
    pub budget_iterations: u64,
    /// Latest accepted exploratory score before optional restoration.
    pub latest_accepted_score: crate::EvaluatedScore,
    /// Score left in the mutable domain for the caller.
    pub returned_score: crate::EvaluatedScore,
    /// Best score found.
    pub best_score: crate::EvaluatedScore,
    /// Final mutable-state policy evidence.
    pub final_state: LnsFinalStateReport,
    /// Complete-state archive summary.
    pub archive: LnsArchiveReport,
    /// Accepted repair count.
    pub accepted_count: u64,
    /// Rejected candidate count.
    pub rejected_count: u64,
    /// Aggregate repair and improvement metrics.
    pub aggregates: LnsAggregateMetrics,
    /// Runtime counters and timers.
    pub runtime: RuntimeMetrics,
    /// Layout-specific hooks.
    pub layout: LayoutObservabilityHooks,
    /// Relationship graph evidence.
    pub relationship_graph: RelationshipGraphEvidence,
}
impl LnsRunObservabilityRecord {
    fn from_report(report: &LnsReport, options: &LnsObservabilityOptions) -> Self {
        Self {
            event_name: ObservabilityEventName::LnsRunSummary,
            span: ObservabilitySpan::new(ObservabilityPhase::Benchmark, &options.run),
            run: options.run.clone(),
            fixture: report.fixture.clone(),
            budget_iterations: report.budget_iterations,
            latest_accepted_score: report.latest_accepted_score.clone(),
            returned_score: report.returned_score.clone(),
            best_score: report.best_score.clone(),
            final_state: report.final_state.clone(),
            archive: report.archive.clone(),
            accepted_count: report.accepted_count,
            rejected_count: report.rejected_count,
            aggregates: LnsAggregateMetrics::from_report(report, &options.runtime),
            runtime: options.runtime.clone(),
            layout: options.layout.clone(),
            relationship_graph: options.relationship_graph.clone(),
        }
    }
}
/// JSONL-friendly row for one LNS iteration.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsIterationObservabilityRecord {
    /// Stable event name.
    pub event_name: ObservabilityEventName,
    /// Stable span fields for trace/log projections.
    pub span: ObservabilitySpan,
    /// Run identity and benchmark metadata.
    pub run: RunMetadata,
    /// Fixture or scenario name.
    pub fixture: String,
    /// Iteration number.
    pub iteration: u64,
    /// Neighborhood name.
    pub neighborhood: String,
    /// Producer or child selector ID.
    pub selector_id: Option<SelectorId>,
    /// Dirty regions associated with the selected scope.
    pub dirty_regions: Vec<RegionKey>,
    /// Source labels that explain generated options.
    pub source_labels: Vec<SourceLabel>,
    /// Typed evidence for selector expansions applied to this neighborhood.
    pub expansions: Vec<NeighborhoodExpansion>,
    /// Target size/severity decision applied by the selector.
    pub difficulty_decision: Option<NeighborhoodDifficultyDecision>,
    /// Compact sampling/ranking summary for this selected neighborhood.
    pub sampling: Option<NeighborhoodSamplingSummary>,
    /// Repair mode when retained in the source report.
    pub repair_mode: ObservedValue<RepairMode>,
    /// Repair budget when retained in the source report.
    pub repair_budget: ObservedValue<CpSolveBudget>,
    /// Backend repair status.
    pub subproblem_status: LnsRepairStatus,
    /// Backend-neutral failure explanation, when repair failed.
    pub failure_explanation: Option<FailureExplanation>,
    /// Candidate evaluations seen in this iteration.
    pub candidate_evaluation_count: usize,
    /// Acceptance decision for the selected or representative candidate.
    pub acceptance_decision: Option<AcceptanceOutcome>,
    /// Memory decision for this iteration.
    pub memory_decision: MemoryDecision,
    /// Whether the selected candidate improved the current score.
    pub improvement: bool,
    /// Whether the iteration failed to improve the current score.
    pub stagnation: bool,
    /// Relationship graph evidence.
    pub relationship_graph: RelationshipGraphEvidence,
}

impl LnsIterationObservabilityRecord {
    fn from_iteration(
        report: &LnsReport,
        iteration: &LnsIterationReport,
        options: &LnsObservabilityOptions,
    ) -> Self {
        let improvement = iteration
            .score_delta
            .as_ref()
            .is_some_and(crate::ScoreDelta::is_improvement);
        Self {
            event_name: ObservabilityEventName::LnsIteration,
            span: ObservabilitySpan::new(ObservabilityPhase::LnsIteration, &options.run)
                .with_backend(iteration.backend.clone())
                .with_iteration(iteration.iteration),
            run: options.run.clone(),
            fixture: report.fixture.clone(),
            iteration: iteration.iteration,
            neighborhood: iteration.neighborhood.name.clone(),
            selector_id: iteration.neighborhood.selector_id.clone(),
            dirty_regions: iteration.neighborhood.dirty_regions.clone(),
            source_labels: iteration.neighborhood.source_labels.clone(),
            expansions: iteration.neighborhood.expansions.clone(),
            difficulty_decision: iteration.neighborhood.difficulty_decision.clone(),
            sampling: iteration
                .neighborhood
                .sampling_decision
                .as_ref()
                .map(NeighborhoodSamplingDecision::summary),
            repair_mode: ObservedValue::unavailable(
                ObservabilityMissingReason::NotCapturedInReport,
            ),
            repair_budget: ObservedValue::unavailable(
                ObservabilityMissingReason::NotCapturedInReport,
            ),
            subproblem_status: iteration.repair_status.clone(),
            failure_explanation: iteration.failure_explanation.clone(),
            candidate_evaluation_count: iteration.candidate_evaluations.len(),
            acceptance_decision: iteration
                .acceptance
                .as_ref()
                .map(|acceptance| acceptance.outcome),
            memory_decision: iteration_memory_decision(iteration),
            improvement,
            stagnation: !improvement,
            relationship_graph: options.relationship_graph.clone(),
        }
    }
}
fn total_candidate_count(report: &LnsReport) -> usize {
    report
        .iterations
        .iter()
        .map(|iteration| iteration.candidate_evaluations.len())
        .sum()
}

fn total_archive_event_count(report: &LnsReport) -> usize {
    report
        .iterations
        .iter()
        .map(|iteration| iteration.archive_events.len())
        .sum()
}

fn iteration_memory_decision(iteration: &LnsIterationReport) -> MemoryDecision {
    if iteration
        .candidate_evaluations
        .iter()
        .any(|candidate| candidate_memory_decision(candidate) == MemoryDecision::Rejected)
    {
        MemoryDecision::Rejected
    } else if iteration
        .memory
        .as_ref()
        .is_some_and(|memory| !memory.is_empty())
    {
        MemoryDecision::Passed
    } else {
        MemoryDecision::NotChecked
    }
}
