// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Coherence of a reported traversal stop with the original request and work.

use super::{OutcomeValidationError, TerminalView};
use crate::{
    CandidateSelectionCommonEvidence, CandidateSelectionSearchTermination,
    CandidateSelectionTerminationDisposition, CpSolveBudget, ExhaustedSearchCycleLimit,
    SearchCycleLimits, StatusFamily,
};

pub(super) fn validate_stop(
    common: &CandidateSelectionCommonEvidence,
    status: StatusFamily,
    observed: usize,
    view: TerminalView,
) -> Result<(), OutcomeValidationError> {
    let disposition = common.termination();
    if !disposition.supports_status(status) {
        return Err(OutcomeValidationError::TerminalStatus {
            status,
            termination: disposition.clone(),
        });
    }
    if let CandidateSelectionTerminationDisposition::Terminated(stop) = disposition {
        let budget = common.budget();
        if !stop_matches_budget(*stop, budget) {
            return Err(OutcomeValidationError::TerminalBudget {
                budget,
                termination: *stop,
            });
        }
        let capacity = common.pool_request().capacity().get();
        if *stop == CandidateSelectionSearchTermination::GoalSatisfied
            && view == TerminalView::FullPool
            && capacity > 1
            && observed <= capacity
        {
            return Err(OutcomeValidationError::GoalWithoutOmission {
                capacity: u64::try_from(capacity).unwrap_or(u64::MAX),
                observed: u64::try_from(observed).unwrap_or(u64::MAX),
            });
        }
    }
    Ok(())
}

fn stop_matches_budget(stop: CandidateSelectionSearchTermination, budget: CpSolveBudget) -> bool {
    use CandidateSelectionSearchTermination::{
        AssignmentBudgetExhausted, FrontierExhausted, GoalSatisfied, SearchCycleBudgetExhausted,
        TimeBudgetExhausted,
    };
    match (stop, budget) {
        (FrontierExhausted | GoalSatisfied, _) => true,
        (AssignmentBudgetExhausted { limit }, CpSolveBudget::AssignmentLimit(requested)) => {
            limit == requested
        }
        (TimeBudgetExhausted { limit }, CpSolveBudget::TimeLimit(requested)) => limit == requested,
        (SearchCycleBudgetExhausted { exhausted }, CpSolveBudget::SearchCycleLimit(limits)) => {
            match (exhausted, limits) {
                (ExhaustedSearchCycleLimit::Total(limit), SearchCycleLimits::Total(total)) => {
                    limit == total
                }
                (
                    ExhaustedSearchCycleLimit::Branching(limit),
                    SearchCycleLimits::Split { branching, .. },
                ) => limit == branching,
                (
                    ExhaustedSearchCycleLimit::Propagation(limit),
                    SearchCycleLimits::Split { propagation, .. },
                ) => limit == propagation,
                _ => false,
            }
        }
        _ => false,
    }
}

pub(super) fn validate_assignment_visits(
    assignments_visited: Option<u64>,
    observed: usize,
    disposition: &CandidateSelectionTerminationDisposition,
) -> Result<(), OutcomeValidationError> {
    let Some(visited) = assignments_visited else {
        return Ok(());
    };
    let observed_count = u64::try_from(observed).unwrap_or(u64::MAX);
    if observed_count > visited {
        return Err(OutcomeValidationError::ObservedBeyondVisited {
            observed: observed_count,
            visited,
        });
    }
    if let CandidateSelectionTerminationDisposition::Terminated(
        CandidateSelectionSearchTermination::AssignmentBudgetExhausted { limit },
    ) = disposition
        && visited != limit.get()
    {
        return Err(OutcomeValidationError::AssignmentStopCount {
            limit: *limit,
            visited,
        });
    }
    Ok(())
}
