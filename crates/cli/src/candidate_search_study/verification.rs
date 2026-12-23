// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent assignment and exhaustive-reference verification.

use constraint_solver_core::{
    AssignmentCheckReport, CandidateSelectionAssignment, CandidateSelectionBackend as _,
    CandidateSelectionPoolRequest, CandidateSelectionProblem, CandidateSelectionSearchTermination,
    CandidateSelectionSolveRequest, CandidateSelectionStatus,
    CandidateSelectionTerminationDisposition, CpSolveBudget,
    DeterministicCandidateSelectionPoolReport, MultiLevelScore, SmallCandidateSelectionBackend,
    ValidatedCandidateModel, check_candidate_selection_assignment,
};

use super::{CandidateStudyError, StudyOracleVerification};

pub(super) fn check_ranked_assignments(
    problem: &CandidateSelectionProblem,
    solutions: &[constraint_solver_core::CandidateSelectionSolution],
) -> Result<Vec<AssignmentCheckReport>, CandidateStudyError> {
    solutions
        .iter()
        .map(|solution| {
            check_assignment(
                problem,
                &solution.assignment,
                solution.rank,
                Some(&solution.score),
            )
        })
        .collect()
}

pub(super) fn check_assignment(
    problem: &CandidateSelectionProblem,
    assignment: &CandidateSelectionAssignment,
    rank: u64,
    expected_score: Option<&MultiLevelScore>,
) -> Result<AssignmentCheckReport, CandidateStudyError> {
    let checked = check_candidate_selection_assignment(
        problem,
        assignment,
        format!("{}/{rank}", problem.name),
    );
    if checked.valid
        && checked
            .score
            .as_ref()
            .is_some_and(|score| expected_score.is_none_or(|expected| &score.score == expected))
    {
        Ok(checked)
    } else {
        Err(CandidateStudyError::Assignment {
            rank,
            checked: Box::new(checked),
        })
    }
}

pub(super) fn exhaustive_reference(
    problem: &CandidateSelectionProblem,
    pool: CandidateSelectionPoolRequest,
) -> Result<DeterministicCandidateSelectionPoolReport, CandidateStudyError> {
    let oracle_outcome = SmallCandidateSelectionBackend.solve_request(
        CandidateSelectionSolveRequest::builder()
            .model(ValidatedCandidateModel::new(problem)?)
            .budget(CpSolveBudget::Unbounded)
            .pool(pool)
            .build(),
    );
    let exhausted = matches!(
        oracle_outcome.termination(),
        CandidateSelectionTerminationDisposition::Terminated(
            CandidateSelectionSearchTermination::FrontierExhausted
        )
    );
    let oracle = oracle_outcome.into_pool_report().deterministic_projection();
    if !exhausted
        || !matches!(
            oracle.status,
            CandidateSelectionStatus::Optimal | CandidateSelectionStatus::Infeasible
        )
    {
        return Err(CandidateStudyError::IncompleteOracle(Box::new(oracle)));
    }
    Ok(oracle)
}

pub(super) fn canonical_goal_threshold(capacity: usize) -> Option<usize> {
    if capacity == 1 {
        Some(1)
    } else {
        capacity.checked_add(1)
    }
}

pub(super) fn compare_oracle(
    problem: &CandidateSelectionProblem,
    stop: CandidateSelectionSearchTermination,
    report: &DeterministicCandidateSelectionPoolReport,
    oracle: &DeterministicCandidateSelectionPoolReport,
) -> Result<StudyOracleVerification, CandidateStudyError> {
    use CandidateSelectionSearchTermination::{
        AssignmentBudgetExhausted, FrontierExhausted, GoalSatisfied, SearchCycleBudgetExhausted,
        TimeBudgetExhausted,
    };

    let cost_free = problem.costs.is_empty() && problem.tuple_costs.is_empty();
    let total = oracle.observed_solutions;
    let capacity = report.requested_count;
    let canonical_goal = if cost_free {
        canonical_goal_threshold(capacity)
    } else {
        None
    };
    // The traversal returns immediately when a cost-free goal is reached.
    // Cycle interruption can occur after the last feasible leaf, whereas an
    // assignment limit is polled only on encountering the next feasible leaf.
    let before_goal = canonical_goal.map_or(total, |goal| (goal - 1).min(total));
    let bounds = match stop {
        FrontierExhausted => Some((total, before_goal)),
        GoalSatisfied => canonical_goal.map(|goal| (goal, goal.min(total))),
        AssignmentBudgetExhausted { limit } => usize::try_from(limit.get())
            .ok()
            .zip(total.checked_sub(1))
            .map(|(count, before_last)| (count, count.min(before_goal).min(before_last))),
        SearchCycleBudgetExhausted { .. } => Some((report.returned_count, before_goal)),
        TimeBudgetExhausted { .. } => return Err(CandidateStudyError::UnsupportedStop(stop)),
    };
    let Some((minimum, maximum)) = bounds.filter(|(minimum, maximum)| minimum <= maximum) else {
        return Err(CandidateStudyError::ImpossibleStop {
            stop,
            capacity,
            observed: report.observed_solutions,
            total,
        });
    };
    if !(minimum..=maximum).contains(&report.observed_solutions) {
        return Err(CandidateStudyError::ObservedCount {
            stop,
            observed: report.observed_solutions,
            minimum,
            maximum,
        });
    }
    match stop {
        FrontierExhausted | GoalSatisfied => {
            if report.status == oracle.status
                && report.pool_status == oracle.pool_status
                && report.solutions == oracle.solutions
            {
                Ok(StudyOracleVerification::ExactResults)
            } else {
                Err(CandidateStudyError::ExactMismatch)
            }
        }
        AssignmentBudgetExhausted { .. } | SearchCycleBudgetExhausted { .. } => {
            if cost_free && !report.solutions.is_empty() {
                if !oracle.solutions.starts_with(&report.solutions) {
                    return Err(CandidateStudyError::PrefixMismatch);
                }
                Ok(StudyOracleVerification::CanonicalBudgetPrefix)
            } else {
                Ok(StudyOracleVerification::BudgetStopOnly)
            }
        }
        TimeBudgetExhausted { .. } => Err(CandidateStudyError::UnsupportedStop(stop)),
    }
}
