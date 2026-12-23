// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::{
    CandidateSelectionAssignment, CandidateSelectionProblem, backend_index::CandidateSelectionIndex,
};
use crate::{CpSolveBudget, MultiLevelScore};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate_selection) struct ParsedAssignmentBudget {
    pub max_assignments: Option<u64>,
    pub budget: CpSolveBudget,
}

pub(in crate::candidate_selection) fn max_assignments_from_budget(
    budget: CpSolveBudget,
) -> Result<ParsedAssignmentBudget, String> {
    match budget {
        CpSolveBudget::Unbounded => Ok(ParsedAssignmentBudget {
            max_assignments: None,
            budget,
        }),
        CpSolveBudget::AssignmentLimit(max_assignments) => Ok(ParsedAssignmentBudget {
            max_assignments: Some(max_assignments.get()),
            budget,
        }),
        CpSolveBudget::SearchCycleLimit(limits) => Err(format!(
            "backend small-candidate-selection does not support search-cycle budget {}",
            limits.label()
        )),
        CpSolveBudget::TimeLimit(duration) => Err(format!(
            "backend small-candidate-selection does not support time budget of {}ms",
            duration.as_millis()
        )),
    }
}

pub(in crate::candidate_selection) fn candidate_score(
    problem: &CandidateSelectionProblem,
    assignment: &CandidateSelectionAssignment,
) -> Result<MultiLevelScore, super::CandidateSelectionValidationError> {
    let index = CandidateSelectionIndex::new(problem)?;
    index.score_assignment(assignment)
}
