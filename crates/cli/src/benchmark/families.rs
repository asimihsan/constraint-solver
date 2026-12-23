// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Runnable quick benchmark family registry.

#![allow(
    clippy::field_scoped_visibility_modifiers,
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "The private CLI benchmark modules share typed execution outcomes."
)]

mod candidate;
mod cp;
mod examples;
mod network;

use std::path::Path;

use constraint_solver_core::{
    CheckerStatus, CpSolveStatus, EvaluatedScore, LnsReport, MultiLevelScore, ProofStatus,
};

use super::{
    BenchmarkError,
    manifest::{BenchmarkCase, ExpectedStatus},
    record::BenchmarkRunMetrics,
    replay::{self, ReplayCaseReport},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct BenchmarkExecutionOptions {
    pub(crate) include_lns_report: bool,
}

impl BenchmarkExecutionOptions {
    pub(crate) const fn new(include_lns_report: bool) -> Self {
        Self { include_lns_report }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BenchmarkCaseOutcome {
    pub(crate) observed_status: Option<ExpectedStatus>,
    pub(crate) observed_objective: Option<i64>,
    pub(crate) checker_status: CheckerStatus,
    pub(crate) proof_status: ProofStatus,
    pub(crate) score_before: Option<EvaluatedScore>,
    pub(crate) score_after: Option<EvaluatedScore>,
    pub(crate) metrics: BenchmarkRunMetrics,
    pub(crate) lns_report: Option<LnsReport>,
    pub(crate) candidate_replay: Option<ReplayCaseReport>,
}

impl BenchmarkCaseOutcome {
    pub(crate) const fn not_run(proof_status: ProofStatus) -> Self {
        Self {
            observed_status: None,
            observed_objective: None,
            checker_status: CheckerStatus::NotRun,
            proof_status,
            score_before: None,
            score_after: None,
            metrics: BenchmarkRunMetrics {
                time_to_first_feasible_ms: None,
                time_to_best_ms: None,
                deterministic_effort: None,
                memory_bytes: None,
            },
            lns_report: None,
            candidate_replay: None,
        }
    }

    pub(crate) fn checked(
        observed_status: ExpectedStatus,
        observed_objective: Option<i64>,
        proof_status: ProofStatus,
        checker_status: CheckerStatus,
    ) -> Self {
        Self {
            observed_status: Some(observed_status),
            observed_objective,
            checker_status,
            proof_status,
            score_before: None,
            score_after: None,
            metrics: BenchmarkRunMetrics::default(),
            lns_report: None,
            candidate_replay: None,
        }
    }

    pub(crate) fn with_scores(mut self, before: EvaluatedScore, after: EvaluatedScore) -> Self {
        self.score_before = Some(before);
        self.score_after = Some(after);
        self
    }

    pub(crate) fn with_lns_report(mut self, report: LnsReport) -> Self {
        self.lns_report = Some(report);
        self
    }
}

fn level_value(score: &MultiLevelScore, level: &str) -> Option<i64> {
    let index = score
        .schema()
        .levels()
        .iter()
        .position(|level_id| level_id.as_str() == level)?;
    score.values().get(index).copied()
}

fn objective_value(score: &MultiLevelScore) -> Option<i64> {
    ["objective", "soft-objective", "soft", "cost"]
        .into_iter()
        .find_map(|level| level_value(score, level))
}

pub(crate) fn runner_available(case: &BenchmarkCase) -> bool {
    case.candidate_replay_path().is_some()
        || case
            .fixture_id
            .as_deref()
            .is_some_and(|fixture_id| route(fixture_id).is_some())
}

pub(crate) fn execute_case(
    case: &BenchmarkCase,
    options: BenchmarkExecutionOptions,
    manifest_path: &Path,
) -> Result<BenchmarkCaseOutcome, BenchmarkError> {
    if let Some(data_path) = case.candidate_replay_path() {
        return Ok(replay::run(case, manifest_path, data_path)?);
    }
    let Some(fixture_id) = case.fixture_id.as_deref() else {
        return Err(BenchmarkError::Execution(format!(
            "{} has no fixture_id for runnable benchmark execution",
            case.case_id
        )));
    };
    let Some(runner) = route(fixture_id) else {
        return Err(BenchmarkError::Execution(format!(
            "{} has no registered benchmark runner for fixture_id {fixture_id}",
            case.case_id
        )));
    };
    runner.run(options)
}

enum FamilyRunner {
    Fallible(fn() -> Result<BenchmarkCaseOutcome, BenchmarkError>),
    Infallible(fn() -> BenchmarkCaseOutcome),
    FallibleWithOptions(
        fn(BenchmarkExecutionOptions) -> Result<BenchmarkCaseOutcome, BenchmarkError>,
    ),
}

const fn fallible(runner: fn() -> Result<BenchmarkCaseOutcome, BenchmarkError>) -> FamilyRunner {
    FamilyRunner::Fallible(runner)
}

const fn infallible(runner: fn() -> BenchmarkCaseOutcome) -> FamilyRunner {
    FamilyRunner::Infallible(runner)
}

const fn fallible_with_options(
    runner: fn(BenchmarkExecutionOptions) -> Result<BenchmarkCaseOutcome, BenchmarkError>,
) -> FamilyRunner {
    FamilyRunner::FallibleWithOptions(runner)
}

impl FamilyRunner {
    fn run(
        self,
        options: BenchmarkExecutionOptions,
    ) -> Result<BenchmarkCaseOutcome, BenchmarkError> {
        match self {
            Self::Fallible(runner) => runner(),
            Self::Infallible(runner) => Ok(runner()),
            Self::FallibleWithOptions(runner) => runner(options),
        }
    }
}

fn route(fixture_id: &str) -> Option<FamilyRunner> {
    match fixture_id {
        "quick:cp:tiny-basics" => Some(fallible(cp::tiny_basics)),
        "quick:cp:latin-square-3-fixed-first-row" => {
            Some(fallible(cp::latin_square_3_fixed_first_row))
        }
        "quick:cp:graph-coloring-triangle-3-colors" => {
            Some(fallible(cp::graph_coloring_triangle_three_colors))
        }
        "quick:cp:graph-coloring-triangle-2-unsat" => {
            Some(fallible(cp::graph_coloring_triangle_two_colors_unsat))
        }
        "quick:cp:pigeonhole-3-into-2-unsat" => Some(fallible(cp::pigeonhole_three_into_two_unsat)),
        "quick:cp:pigeonhole-2-into-2-control" => {
            Some(fallible(cp::pigeonhole_two_into_two_control))
        }
        "quick:candidate:exact-one-no-cost" => Some(fallible(candidate::exact_one_no_cost)),
        "quick:candidate:hard-conflict-lowest-cost" => {
            Some(fallible(candidate::hard_conflict_lowest_cost))
        }
        "quick:candidate:optional-cost-defaults-to-zero" => {
            Some(fallible(candidate::optional_cost_defaults_to_zero))
        }
        "quick:candidate:no-cost-conflict" => Some(fallible(candidate::no_cost_conflict)),
        "quick:candidate:graph-coloring-conflict-graph" => {
            Some(fallible(candidate::graph_coloring_conflict_graph))
        }
        "quick:candidate:infeasible-singleton-conflict" => {
            Some(fallible(candidate::infeasible_singleton_conflict))
        }
        "quick:candidate:negative-cost" => Some(fallible(candidate::negative_cost)),
        "quick:diagram:layout-label-placement" => {
            Some(infallible(examples::diagram_layout_label_placement))
        }
        "quick:diagram:route-path" => Some(infallible(examples::diagram_route_path)),
        "quick:diagram:cp-repair" => Some(fallible_with_options(examples::diagram_cp_repair)),
        "quick:diagram:lns-shared-lane" => {
            Some(fallible_with_options(examples::diagram_lns_shared_lane))
        }
        "quick:example:nqueens-4" => Some(infallible(examples::nqueens)),
        "quick:example:employee-scheduling-week" => Some(infallible(examples::employee_scheduling)),
        "quick:example:ackley-one-dimensional" => Some(infallible(examples::ackley)),
        "quick:network:circuit-allocation-candidate-paths" => {
            Some(fallible(network::circuit_allocation_candidate_paths))
        }
        "quick:network:edge-disjoint-paths" => Some(fallible(network::edge_disjoint_paths)),
        "quick:network:routing-wavelength-assignment" => {
            Some(fallible(network::routing_wavelength_assignment))
        }
        _unknown => None,
    }
}

pub(super) const fn expected_status_from_cp(status: &CpSolveStatus) -> ExpectedStatus {
    match status {
        CpSolveStatus::Optimal => ExpectedStatus::Optimal,
        CpSolveStatus::Feasible => ExpectedStatus::Satisfiable,
        CpSolveStatus::Infeasible => ExpectedStatus::Infeasible,
        CpSolveStatus::Unknown => ExpectedStatus::Unknown,
        CpSolveStatus::Unsupported { .. } => ExpectedStatus::Unsupported,
    }
}

pub(super) const fn proof_status_from_cp(status: &CpSolveStatus) -> ProofStatus {
    match status {
        CpSolveStatus::Optimal => ProofStatus::ProvenOptimal,
        CpSolveStatus::Feasible => ProofStatus::Feasible,
        CpSolveStatus::Infeasible => ProofStatus::ProvenInfeasible,
        CpSolveStatus::Unknown => ProofStatus::Unknown,
        CpSolveStatus::Unsupported { .. } => ProofStatus::Unsupported,
    }
}
