// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::validation::{
    OutcomeValidationError, TerminalPayload, TerminalPayloadDraft, TerminalView,
};
use super::{
    CandidateSelectionAssignment, CandidateSelectionNonEmptySolutions, CandidateSelectionOutcome,
    CandidateSelectionPoolPhaseMetrics, CandidateSelectionPoolStatus, CandidateSelectionSolution,
    CandidateSelectionSolutionRetention,
};
use crate::{BackendEvidence, BackendSlot, CandidateSelectionStatus};

#[path = "reports_outcome_build.rs"]
mod build;
#[expect(
    clippy::too_many_arguments,
    reason = "serde wire fields map to one terminal payload"
)]
pub(super) fn from_single_wire(
    problem: String,
    backend: BackendSlot,
    status: CandidateSelectionStatus,
    assignment: Option<CandidateSelectionAssignment>,
    score: Option<crate::MultiLevelScore>,
    assignments_visited: Option<u64>,
    evidence: Vec<BackendEvidence>,
) -> Result<CandidateSelectionOutcome, OutcomeValidationError> {
    let retention = match (assignment, score) {
        (Some(assignment_value), Some(score_value)) => {
            CandidateSelectionSolutionRetention::NonEmpty(CandidateSelectionNonEmptySolutions::one(
                CandidateSelectionSolution {
                    assignment: assignment_value,
                    score: score_value,
                    rank: 0,
                },
            ))
        }
        (None, None) => CandidateSelectionSolutionRetention::None,
        (Some(_), None) | (None, Some(_)) => {
            return Err(OutcomeValidationError::ReturnedCount {
                returned: 1,
                solutions: 0,
            });
        }
    };
    let solutions = retention.into_vec();
    // This is a single-result view of the original solve, not a new K=1
    // request. Validate its retained cardinality without rewriting that request.
    let (common, _) =
        super::common_evidence_parser::parse_common_evidence(backend, evidence.clone())?
            .into_parts();
    let requested_count = common.pool_request().capacity().get();
    let pool_status = pool_status_for(status.family(), requested_count, solutions.len());
    TerminalPayload::try_from(
        TerminalPayloadDraft::builder()
            .problem(problem)
            .backend(backend)
            .status(status)
            .pool_status(pool_status)
            .requested_count(requested_count)
            .observed_solutions(solutions.len())
            .deduplicated_count(0)
            .view(TerminalView::SingleResult)
            .maybe_assignments_visited(assignments_visited)
            .solutions(solutions)
            .evidence(evidence)
            .build(),
    )
    .map(Into::into)
}

pub(super) const fn pool_status_for(
    status: crate::StatusFamily,
    requested: usize,
    observed: usize,
) -> CandidateSelectionPoolStatus {
    use crate::StatusFamily::{Feasible, Infeasible, Optimal, Unknown, Unsupported};
    match status {
        Unsupported => CandidateSelectionPoolStatus::Unsupported,
        _ if requested == 1 => CandidateSelectionPoolStatus::SingleCandidate,
        Optimal if observed > requested => CandidateSelectionPoolStatus::Truncated,
        Optimal | Infeasible => CandidateSelectionPoolStatus::Exhausted,
        Feasible | Unknown => CandidateSelectionPoolStatus::Truncated,
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "serde pool wire fields map to one terminal payload"
)]
pub(super) fn from_pool_wire(
    problem: String,
    backend: BackendSlot,
    status: CandidateSelectionStatus,
    pool_status: CandidateSelectionPoolStatus,
    requested_count: usize,
    returned_count: usize,
    observed_solutions: usize,
    deduplicated_count: usize,
    assignments_visited: Option<u64>,
    solutions: Vec<CandidateSelectionSolution>,
    evidence: Vec<BackendEvidence>,
    pool_metrics: Option<CandidateSelectionPoolPhaseMetrics>,
) -> Result<CandidateSelectionOutcome, OutcomeValidationError> {
    if returned_count != solutions.len() {
        return Err(OutcomeValidationError::ReturnedCount {
            returned: returned_count,
            solutions: solutions.len(),
        });
    }
    TerminalPayload::try_from(
        TerminalPayloadDraft::builder()
            .problem(problem)
            .backend(backend)
            .status(status)
            .pool_status(pool_status)
            .requested_count(requested_count)
            .observed_solutions(observed_solutions)
            .deduplicated_count(deduplicated_count)
            .maybe_assignments_visited(assignments_visited)
            .solutions(solutions)
            .evidence(evidence)
            .maybe_pool_metrics(pool_metrics)
            .build(),
    )
    .map(Into::into)
}
