// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Usefulness metrics for LNS ablation rows.

use serde::{Deserialize, Serialize};

use super::super::ObjectiveOutcome;
use crate::{
    EvaluatedScore, LnsAggregateMetrics, LnsReport, ObservabilityMissingReason, ObservedValue,
    Ratio, RuntimeMetrics, SearchReport, telemetry::TraceEventKind,
};

use super::super::common::{objective_outcome, rate_per_second};

/// One score point in a deterministic objective trajectory.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsObjectivePoint {
    /// Iteration index for the observed score.
    pub iteration: u64,
    /// Domain-owned score observed at this point.
    pub score: EvaluatedScore,
}

impl LnsObjectivePoint {
    /// Creates one objective trajectory point.
    #[must_use]
    pub const fn new(iteration: u64, score: EvaluatedScore) -> Self {
        Self { iteration, score }
    }
}

/// Usefulness metrics shared by exact, local-search, and CP+LNS ablation rows.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsUsefulnessMetrics {
    /// Fraction of seeds or attempts that produced a feasible checked result.
    pub feasibility_rate: ObservedValue<Ratio>,
    /// Time to first feasible solution in milliseconds.
    pub time_to_first_feasible_ms: ObservedValue<u64>,
    /// Time to best feasible solution in milliseconds.
    pub time_to_best_ms: ObservedValue<u64>,
    /// Domain-owned score trajectory.
    pub objective_over_time: Vec<LnsObjectivePoint>,
    /// Categorical objective change from initial to best.
    pub objective_outcome: ObjectiveOutcome,
    /// Fraction of LNS iterations where repair produced at least one candidate.
    pub repair_feasibility_rate: ObservedValue<Ratio>,
    /// Fraction of LNS iterations that selected and applied a candidate.
    pub neighborhood_hit_rate: ObservedValue<Ratio>,
    /// Fraction of LNS iterations that accepted an improving candidate.
    pub accepted_improvement_rate: ObservedValue<Ratio>,
    /// Domain score evaluations per second when measured by the harness.
    pub score_evaluation_throughput_per_second: ObservedValue<Ratio>,
    /// Local-search move evaluations per second when available.
    pub move_evaluation_throughput_per_second: ObservedValue<Ratio>,
}

impl LnsUsefulnessMetrics {
    /// Builds metrics from a completed LNS report.
    #[must_use]
    pub fn from_lns_report(report: &LnsReport, runtime: &RuntimeMetrics) -> Self {
        let aggregate = lns_metrics_input(report);
        let lns_aggregate = LnsAggregateMetrics::from_report(report, runtime);
        Self {
            feasibility_rate: multi_level_feasibility_ratio(&report.best_score),
            time_to_first_feasible_ms: runtime.time_to_first_feasible_ms,
            time_to_best_ms: runtime.time_to_best_ms,
            objective_over_time: aggregate.objective_over_time,
            objective_outcome: lns_aggregate.objective_outcome,
            repair_feasibility_rate: lns_aggregate.repair_feasibility_rate,
            neighborhood_hit_rate: lns_aggregate.neighborhood_hit_rate,
            accepted_improvement_rate: lns_aggregate.accepted_improvement_rate,
            score_evaluation_throughput_per_second: rate_per_second(
                aggregate.score_evaluation_count,
                runtime,
            ),
            ..Self::unavailable()
        }
    }

    /// Builds metrics from a completed local-search report.
    #[must_use]
    pub fn from_search_report(report: &SearchReport, runtime: &RuntimeMetrics) -> Self {
        let aggregate = search_metrics_input(report);
        Self {
            feasibility_rate: multi_level_feasibility_ratio(&report.best_score),
            time_to_first_feasible_ms: runtime.time_to_first_feasible_ms,
            time_to_best_ms: runtime.time_to_best_ms,
            objective_over_time: aggregate.objective_over_time,
            objective_outcome: objective_outcome(&report.initial_score, &report.best_score),
            score_evaluation_throughput_per_second: rate_per_second(aggregate.move_count, runtime),
            move_evaluation_throughput_per_second: rate_per_second(aggregate.move_count, runtime),
            ..Self::unavailable()
        }
    }

    /// Builds metrics from an exact CP result after domain apply/rescore.
    #[must_use]
    pub fn from_exact_score(score: Option<EvaluatedScore>, runtime: &RuntimeMetrics) -> Self {
        let feasibility_rate = score.as_ref().map_or(
            ObservedValue::reported(Ratio::new(0, 1)),
            multi_level_feasibility_ratio,
        );
        let objective_over_time =
            score.map_or_default(|domain_score| vec![LnsObjectivePoint::new(0, domain_score)]);
        Self {
            feasibility_rate,
            time_to_first_feasible_ms: runtime.time_to_first_feasible_ms,
            time_to_best_ms: runtime.time_to_best_ms,
            objective_over_time,
            score_evaluation_throughput_per_second: rate_per_second(1, runtime),
            ..Self::unavailable()
        }
    }

    /// Creates unavailable metrics for unsupported or non-applicable rows.
    #[must_use]
    pub const fn unavailable() -> Self {
        Self {
            feasibility_rate: not_applicable(),
            time_to_first_feasible_ms: not_applicable(),
            time_to_best_ms: not_applicable(),
            objective_over_time: Vec::new(),
            objective_outcome: ObjectiveOutcome::Incomparable,
            repair_feasibility_rate: not_applicable(),
            neighborhood_hit_rate: not_applicable(),
            accepted_improvement_rate: not_applicable(),
            score_evaluation_throughput_per_second: not_applicable(),
            move_evaluation_throughput_per_second: not_applicable(),
        }
    }
}

fn lns_metrics_input(report: &LnsReport) -> LnsMetricsInput {
    let mut aggregate = LnsMetricsInput {
        objective_over_time: vec![LnsObjectivePoint::new(0, report.seed_score.clone())],
        ..LnsMetricsInput::default()
    };
    for iteration in &report.iterations {
        aggregate.score_evaluation_count = aggregate
            .score_evaluation_count
            .saturating_add(score_evaluation_count(iteration));
        aggregate.objective_over_time.push(LnsObjectivePoint::new(
            iteration.iteration.saturating_add(1),
            iteration.best_score.clone(),
        ));
    }
    aggregate
}

fn search_metrics_input(report: &SearchReport) -> SearchMetricsInput {
    let mut aggregate = SearchMetricsInput {
        objective_over_time: vec![LnsObjectivePoint::new(0, report.initial_score.clone())],
        ..SearchMetricsInput::default()
    };
    for event in &report.events {
        if event.kind == TraceEventKind::CandidateEvaluated {
            aggregate.move_count = aggregate.move_count.saturating_add(1);
        }
        if event.kind == TraceEventKind::MoveAccepted
            && let Some(score) = event.score.clone()
        {
            aggregate
                .objective_over_time
                .push(LnsObjectivePoint::new(event.iteration, score));
        }
    }
    aggregate
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct LnsMetricsInput {
    score_evaluation_count: u64,
    objective_over_time: Vec<LnsObjectivePoint>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct SearchMetricsInput {
    move_count: u64,
    objective_over_time: Vec<LnsObjectivePoint>,
}

const fn multi_level_feasibility_ratio(score: &EvaluatedScore) -> ObservedValue<Ratio> {
    match score.status {
        crate::EvaluationStatus::ModelFeasible => ObservedValue::reported(Ratio::new(1, 1)),
        crate::EvaluationStatus::ModelInfeasible => ObservedValue::reported(Ratio::new(0, 1)),
    }
}

fn score_evaluation_count(iteration: &crate::LnsIterationReport) -> u64 {
    iteration
        .candidate_evaluations
        .iter()
        .filter(|candidate| candidate.post_apply_score().is_some())
        .count()
        .try_into()
        .unwrap_or(u64::MAX)
}

const fn not_applicable<T>() -> ObservedValue<T> {
    ObservedValue::unavailable(ObservabilityMissingReason::NotApplicable)
}
