// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Clock and terminal projection for the whole pool request.

use std::time::Duration;

use constraint_solver_core::{
    CandidateSelectionSearchTermination, CandidateSelectionTerminationDisposition, CpSolveBudget,
};
use pumpkin_core::termination::Instant;

pub(super) fn request_scope_stop(
    stop: CandidateSelectionTerminationDisposition,
    budget: CpSolveBudget,
) -> CandidateSelectionTerminationDisposition {
    match (stop, budget) {
        (
            CandidateSelectionTerminationDisposition::Terminated(
                CandidateSelectionSearchTermination::TimeBudgetExhausted { .. },
            ),
            CpSolveBudget::TimeLimit(limit),
        ) => CandidateSelectionTerminationDisposition::Terminated(
            CandidateSelectionSearchTermination::TimeBudgetExhausted { limit },
        ),
        (stage_stop, _) => stage_stop,
    }
}

pub(super) fn time_limited_started_at(budget: CpSolveBudget) -> Option<Instant> {
    match budget {
        CpSolveBudget::TimeLimit(_) => Some(Instant::now()),
        CpSolveBudget::Unbounded
        | CpSolveBudget::AssignmentLimit(_)
        | CpSolveBudget::SearchCycleLimit(_) => None,
    }
}

pub(super) fn pool_iteration_budget(
    budget: CpSolveBudget,
    started: Option<Instant>,
    first_iteration: bool,
) -> Result<CpSolveBudget, Duration> {
    match budget {
        CpSolveBudget::TimeLimit(duration) => {
            let elapsed = started.map_or(duration, |start| start.elapsed());
            let remaining = duration.saturating_sub(elapsed);
            if remaining.is_zero() && !first_iteration {
                Err(duration)
            } else {
                Ok(CpSolveBudget::TimeLimit(remaining))
            }
        }
        CpSolveBudget::Unbounded
        | CpSolveBudget::AssignmentLimit(_)
        | CpSolveBudget::SearchCycleLimit(_) => Ok(budget),
    }
}
