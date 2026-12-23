// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Terminal cardinality and status projection for the conflict-graph report.

use std::num::NonZeroUsize;

use constraint_solver_model::{
    CandidateSelectionOutcomeProjectionCause, CandidateSelectionSearchTermination,
};

use crate::engine::{BudgetStop, SearchTerminal};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SearchReportStatus {
    Optimal,
    Feasible,
    Infeasible,
    Unknown,
}

#[cfg(test)]
impl SearchReportStatus {
    pub(super) const fn public(self) -> constraint_solver_model::CandidateSelectionStatus {
        match self {
            Self::Optimal => constraint_solver_model::CandidateSelectionStatus::Optimal,
            Self::Feasible => constraint_solver_model::CandidateSelectionStatus::Feasible,
            Self::Infeasible => constraint_solver_model::CandidateSelectionStatus::Infeasible,
            Self::Unknown => constraint_solver_model::CandidateSelectionStatus::Unknown,
        }
    }
}

pub(super) fn terminal_status(
    terminal: &SearchTerminal,
    retained: usize,
    requested: NonZeroUsize,
) -> Result<SearchReportStatus, CandidateSelectionOutcomeProjectionCause> {
    let requested_count = requested.get();
    match terminal {
        SearchTerminal::GoalSatisfied if requested_count != 1 => {
            return Err(CandidateSelectionOutcomeProjectionCause::GoalRequest {
                requested: requested_count,
            });
        }
        SearchTerminal::GoalSatisfied if retained != 1 => {
            return Err(CandidateSelectionOutcomeProjectionCause::GoalCardinality { retained });
        }
        SearchTerminal::MoreSolutionsExist if requested_count == 1 => {
            return Err(
                CandidateSelectionOutcomeProjectionCause::MoreSolutionsRequest {
                    requested: requested_count,
                },
            );
        }
        SearchTerminal::MoreSolutionsExist if retained != requested_count => {
            return Err(
                CandidateSelectionOutcomeProjectionCause::MoreSolutionsCardinality {
                    requested: requested_count,
                    retained,
                },
            );
        }
        SearchTerminal::Exhausted | SearchTerminal::BudgetExhausted(_)
            if requested_count == 1 && retained > 1 =>
        {
            return Err(
                CandidateSelectionOutcomeProjectionCause::SingleRetainedBeyondOne { retained },
            );
        }
        SearchTerminal::Failed(_) if retained != 0 => {
            return Err(CandidateSelectionOutcomeProjectionCause::FailedRetained { retained });
        }
        SearchTerminal::Exhausted | SearchTerminal::BudgetExhausted(_)
            if retained > requested_count =>
        {
            return Err(
                CandidateSelectionOutcomeProjectionCause::RetainedBeyondRequest {
                    requested: requested_count,
                    retained,
                },
            );
        }
        SearchTerminal::Exhausted
        | SearchTerminal::GoalSatisfied
        | SearchTerminal::MoreSolutionsExist
        | SearchTerminal::BudgetExhausted(_)
        | SearchTerminal::Failed(_) => {}
    }
    let status = match terminal {
        SearchTerminal::Exhausted if retained == 0 => SearchReportStatus::Infeasible,
        SearchTerminal::Exhausted
        | SearchTerminal::GoalSatisfied
        | SearchTerminal::MoreSolutionsExist => SearchReportStatus::Optimal,
        SearchTerminal::BudgetExhausted(_) if retained == 0 => SearchReportStatus::Unknown,
        SearchTerminal::BudgetExhausted(_) => SearchReportStatus::Feasible,
        SearchTerminal::Failed(_) => SearchReportStatus::Unknown,
    };
    Ok(status)
}

/// Projects the traversal terminal into its published termination.
///
/// The budget is no longer an argument. It used to be, and the mapping had to
/// re-derive which limit had stopped the run from the budget family — which
/// worked only while there was one search-cycle limit to choose from, and had
/// an arm mapping a budget stop under an unbounded budget to
/// `FrontierExhausted`, a state that would have been a lie had it been
/// reachable. The terminal now carries the answer.
pub(super) fn search_termination(terminal: SearchTerminal) -> CandidateSelectionSearchTermination {
    match terminal {
        SearchTerminal::Exhausted | SearchTerminal::Failed(_) => {
            CandidateSelectionSearchTermination::FrontierExhausted
        }
        SearchTerminal::GoalSatisfied | SearchTerminal::MoreSolutionsExist => {
            CandidateSelectionSearchTermination::GoalSatisfied
        }
        SearchTerminal::BudgetExhausted(BudgetStop::Assignments(limit)) => {
            CandidateSelectionSearchTermination::AssignmentBudgetExhausted { limit }
        }
        SearchTerminal::BudgetExhausted(BudgetStop::SearchCycles(exhausted)) => {
            CandidateSelectionSearchTermination::SearchCycleBudgetExhausted { exhausted }
        }
    }
}
