// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic local search runner.

use crate::{
    EvaluatedScore, EvaluationStatus, EvaluationStatusError, MultiLevelAcceptanceFailure,
    ScoreComparisonError,
    budget::SearchBudget,
    policy::{
        MultiLevelAcceptancePolicyConfig, MultiLevelAcceptancePolicyState,
        MultiLevelAcceptanceReport,
    },
    problem::ReversibleProblem,
    result::{SearchOutcome, SearchReport, StopReason},
    tabu::{TabuKey, TabuMemory},
    telemetry::{TraceEvent, TraceEventKind, TraceRecorder},
};
use thiserror::Error;

/// Invalid score evidence supplied to local search.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum SearchRunError {
    /// Initial score could not initialize acceptance state.
    #[error(transparent)]
    Acceptance(#[from] MultiLevelAcceptanceFailure),
    /// Target score was not model-feasible.
    #[error("invalid target score status: {0}")]
    TargetStatus(EvaluationStatusError),
    /// Target score schema differed from the run schema.
    #[error("target score comparison failed: {0}")]
    TargetSchema(ScoreComparisonError),
}

/// Search runner options.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchOptions {
    /// Number of iterations a move key remains tabu after acceptance.
    pub tabu_tenure: u64,
    /// Maximum number of final violations to include in reports.
    pub violation_limit: usize,
    /// Candidate acceptance policy.
    pub acceptance: MultiLevelAcceptancePolicyConfig,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            tabu_tenure: 2,
            violation_limit: 5,
            acceptance: MultiLevelAcceptancePolicyConfig::default(),
        }
    }
}

impl SearchOptions {
    /// Sets the candidate acceptance policy.
    #[must_use]
    pub const fn with_acceptance(mut self, acceptance: MultiLevelAcceptancePolicyConfig) -> Self {
        self.acceptance = acceptance;
        self
    }
}

/// Runs deterministic local search with tabu memory.
pub fn run_search<P: ReversibleProblem>(
    problem: &mut P,
    budget: SearchBudget,
    options: SearchOptions,
) -> Result<SearchReport, SearchRunError> {
    let initial_score = problem.current_score();
    let mut state = SearchState::new(&initial_score, &options, budget.max_iterations)?;
    validate_target(&initial_score, budget.target_score.as_ref())?;

    for iteration in 0..budget.max_iterations {
        if target_reached(&state.current_score, &budget) {
            state.stop_reason = StopReason::TargetScoreReached;
            state.stop_iteration = iteration;
            break;
        }
        if !state.run_iteration(problem, &budget, &options, iteration)? {
            break;
        }
    }

    state.recorder.push(search_stopped_event(
        state.stop_iteration,
        &state.current_score,
        state.stop_reason,
    ));
    Ok(finish_report(
        problem,
        &budget,
        &options,
        state.finish(initial_score),
    ))
}

fn validate_target(
    initial: &EvaluatedScore,
    target: Option<&EvaluatedScore>,
) -> Result<(), SearchRunError> {
    let Some(target_score) = target else {
        return Ok(());
    };
    target_score
        .require_status(EvaluationStatus::ModelFeasible)
        .map_err(SearchRunError::TargetStatus)?;
    initial
        .compare_score(target_score)
        .map_err(SearchRunError::TargetSchema)?;
    Ok(())
}

fn target_reached(score: &EvaluatedScore, budget: &SearchBudget) -> bool {
    budget.target_score.as_ref().is_some_and(|target| {
        score
            .compare_score(target)
            .is_ok_and(|order| !order.is_gt())
    })
}

fn iteration_stopped(
    stop_reason: &mut StopReason,
    stop_iteration: &mut u64,
    iteration: u64,
    accepted_this_iteration: bool,
) -> bool {
    if *stop_reason == StopReason::TargetScoreReached {
        return true;
    }
    if accepted_this_iteration {
        return false;
    }
    *stop_reason = StopReason::NoAcceptedMove;
    *stop_iteration = iteration;
    true
}

fn search_stopped_event(
    iteration: u64,
    score: &EvaluatedScore,
    stop_reason: StopReason,
) -> TraceEvent {
    TraceEvent::new(iteration, TraceEventKind::SearchStopped)
        .with_score(score.clone())
        .with_note(format!("{stop_reason:?}"))
}

struct SearchState {
    current_score: EvaluatedScore,
    best_score: EvaluatedScore,
    acceptance: MultiLevelAcceptancePolicyState,
    accepted_count: u64,
    rejected_count: u64,
    recorder: TraceRecorder,
    tabu: TabuMemory,
    stop_reason: StopReason,
    stop_iteration: u64,
}

impl SearchState {
    fn new(
        initial_score: &EvaluatedScore,
        options: &SearchOptions,
        stop_iteration: u64,
    ) -> Result<Self, MultiLevelAcceptanceFailure> {
        Ok(Self {
            current_score: initial_score.clone(),
            best_score: initial_score.clone(),
            acceptance: options.acceptance.state(initial_score)?,
            accepted_count: 0,
            rejected_count: 0,
            recorder: TraceRecorder::default(),
            tabu: TabuMemory::default(),
            stop_reason: StopReason::IterationLimit,
            stop_iteration,
        })
    }

    fn run_iteration<P: ReversibleProblem>(
        &mut self,
        problem: &mut P,
        budget: &SearchBudget,
        options: &SearchOptions,
        iteration: u64,
    ) -> Result<bool, MultiLevelAcceptanceFailure> {
        self.tabu.expire(iteration);
        let moves = problem.propose_moves(iteration, budget.seed);
        let mut accepted_this_iteration = false;

        for candidate in moves {
            if self.evaluate_candidate(problem, budget, options, iteration, candidate)? {
                accepted_this_iteration = true;
                break;
            }
        }

        Ok(!iteration_stopped(
            &mut self.stop_reason,
            &mut self.stop_iteration,
            iteration,
            accepted_this_iteration,
        ))
    }

    fn evaluate_candidate<P: ReversibleProblem>(
        &mut self,
        problem: &mut P,
        budget: &SearchBudget,
        options: &SearchOptions,
        iteration: u64,
        candidate: P::Move,
    ) -> Result<bool, MultiLevelAcceptanceFailure> {
        let move_key = problem.move_key(&candidate);
        let dirty_regions = problem.dirty_regions(&candidate);
        let undo = problem.apply(&candidate);
        let candidate_score = problem.current_score();
        let tabu_key = TabuKey::Move(move_key.clone());

        self.recorder.push(candidate_evaluated_event(
            iteration,
            move_key.clone(),
            candidate_score.clone(),
            dirty_regions.clone(),
        ));

        let acceptance_report =
            self.acceptance
                .decide(&self.current_score, &candidate_score, &self.best_score);
        if acceptance_report.failure.is_some() {
            problem.undo(undo);
            self.rejected_count = self.rejected_count.saturating_add(1);
            self.recorder.push(move_rejected_event(
                iteration,
                move_key,
                candidate_score,
                dirty_regions,
                acceptance_report,
            ));
            return Ok(false);
        }

        if self
            .tabu
            .rejects(&tabu_key, iteration, &candidate_score, &self.best_score)
        {
            problem.undo(undo);
            self.rejected_count += 1;
            self.recorder.push(tabu_rejected_event(
                iteration,
                move_key,
                candidate_score,
                dirty_regions,
            ));
            return Ok(false);
        }

        if !acceptance_report.accepted() {
            problem.undo(undo);
            self.rejected_count += 1;
            self.recorder.push(move_rejected_event(
                iteration,
                move_key,
                candidate_score,
                dirty_regions,
                acceptance_report,
            ));
            return Ok(false);
        }

        if let Err(failure) = self.acceptance.observe(&acceptance_report) {
            problem.undo(undo);
            return Err(failure);
        }
        self.current_score = candidate_score;
        if self
            .current_score
            .compare_score(&self.best_score)
            .is_ok_and(std::cmp::Ordering::is_lt)
        {
            self.best_score = self.current_score.clone();
        }
        self.tabu.remember(tabu_key, iteration, options.tabu_tenure);
        self.accepted_count += 1;
        self.recorder.push(move_accepted_event(
            iteration,
            move_key,
            self.current_score.clone(),
            dirty_regions,
            acceptance_report,
        ));
        if target_reached(&self.current_score, budget) {
            self.stop_reason = StopReason::TargetScoreReached;
            self.stop_iteration = iteration;
        }
        Ok(true)
    }

    fn finish(self, initial_score: EvaluatedScore) -> FinishedSearch {
        FinishedSearch {
            initial_score,
            current_score: self.current_score,
            best_score: self.best_score,
            accepted_count: self.accepted_count,
            rejected_count: self.rejected_count,
            stop_reason: self.stop_reason,
            recorder: self.recorder,
        }
    }
}

fn candidate_evaluated_event(
    iteration: u64,
    move_key: crate::MoveKey,
    score: EvaluatedScore,
    dirty_regions: Vec<crate::RegionKey>,
) -> TraceEvent {
    TraceEvent::new(iteration, TraceEventKind::CandidateEvaluated)
        .with_move_key(move_key)
        .with_score(score)
        .with_dirty_regions(dirty_regions)
}

fn tabu_rejected_event(
    iteration: u64,
    move_key: crate::MoveKey,
    score: EvaluatedScore,
    dirty_regions: Vec<crate::RegionKey>,
) -> TraceEvent {
    TraceEvent::new(iteration, TraceEventKind::TabuRejected)
        .with_move_key(move_key)
        .with_score(score)
        .with_dirty_regions(dirty_regions)
}

fn move_accepted_event(
    iteration: u64,
    move_key: crate::MoveKey,
    score: EvaluatedScore,
    dirty_regions: Vec<crate::RegionKey>,
    acceptance: MultiLevelAcceptanceReport,
) -> TraceEvent {
    TraceEvent::new(iteration, TraceEventKind::MoveAccepted)
        .with_move_key(move_key)
        .with_score(score)
        .with_dirty_regions(dirty_regions)
        .with_acceptance(acceptance)
}

fn move_rejected_event(
    iteration: u64,
    move_key: crate::MoveKey,
    score: EvaluatedScore,
    dirty_regions: Vec<crate::RegionKey>,
    acceptance: MultiLevelAcceptanceReport,
) -> TraceEvent {
    TraceEvent::new(iteration, TraceEventKind::MoveRejected)
        .with_move_key(move_key)
        .with_score(score)
        .with_dirty_regions(dirty_regions)
        .with_acceptance(acceptance)
}

struct FinishedSearch {
    initial_score: EvaluatedScore,
    current_score: EvaluatedScore,
    best_score: EvaluatedScore,
    accepted_count: u64,
    rejected_count: u64,
    stop_reason: StopReason,
    recorder: TraceRecorder,
}

fn finish_report<P: ReversibleProblem>(
    problem: &P,
    budget: &SearchBudget,
    options: &SearchOptions,
    finished: FinishedSearch,
) -> SearchReport {
    let outcome = if finished.best_score.status == EvaluationStatus::ModelFeasible {
        SearchOutcome::BestKnown
    } else {
        SearchOutcome::Unknown
    };
    SearchReport {
        schema_version: crate::result::SEARCH_REPORT_SCHEMA_VERSION,
        fixture: problem.fixture_name().to_owned(),
        seed: budget.seed,
        budget_iterations: budget.max_iterations,
        initial_score: finished.initial_score,
        final_score: finished.current_score,
        best_score: finished.best_score,
        accepted_count: finished.accepted_count,
        rejected_count: finished.rejected_count,
        outcome,
        stop_reason: finished.stop_reason,
        top_violations: problem.top_violations(options.violation_limit),
        events: finished.recorder.into_events(),
    }
}
