// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_core::{
    CandidateSelectionProblem, CandidateSelectionReport, CpSolveStatus,
    check_candidate_selection_assignment,
};

use super::{CandidateProfileCase, ProfileError};

pub(super) const fn validate_repetition_counts(
    case: CandidateProfileCase,
    repetitions: u64,
    feasible: u64,
    infeasible: u64,
) -> Result<(), ProfileError> {
    let expected_satisfiable = case.expected_satisfiable();
    let valid = if expected_satisfiable {
        feasible == repetitions && infeasible == 0
    } else {
        infeasible == repetitions && feasible == 0
    };
    if valid {
        Ok(())
    } else {
        Err(ProfileError::RepetitionMismatch {
            case: case.name(),
            expected_satisfiable,
            repetitions,
            feasible,
            infeasible,
        })
    }
}

pub(super) const fn status_name(status: &CpSolveStatus) -> &'static str {
    match status {
        CpSolveStatus::Optimal => "optimal",
        CpSolveStatus::Feasible => "feasible",
        CpSolveStatus::Infeasible => "infeasible",
        CpSolveStatus::Unknown => "unknown",
        CpSolveStatus::Unsupported { .. } => "unsupported",
    }
}

pub(super) fn validate_ordinary_admission(
    case: CandidateProfileCase,
    backend: &'static str,
    problem: &CandidateSelectionProblem,
    report: &CandidateSelectionReport,
) -> Result<(), ProfileError> {
    match (report.status(), report.assignment()) {
        (CpSolveStatus::Optimal | CpSolveStatus::Feasible, Some(assignment)) => {
            let check = check_candidate_selection_assignment(problem, assignment, case.name());
            if check.valid {
                Ok(())
            } else {
                Err(ProfileError::InvalidAssignment {
                    case: case.name(),
                    backend,
                    rank: 0,
                })
            }
        }
        (CpSolveStatus::Infeasible, None) if !case.expected_satisfiable() => Ok(()),
        (status @ (CpSolveStatus::Unknown | CpSolveStatus::Unsupported { .. }), _) => {
            Err(ProfileError::UnexpectedStatus {
                case: case.name(),
                status,
            })
        }
        (status, _) => Err(ProfileError::UnexpectedStatus {
            case: case.name(),
            status,
        }),
    }
}
