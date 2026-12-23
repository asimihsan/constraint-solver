// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::common_evidence_parser::parse_common_evidence;
use super::outcome::pool_status_for;
use super::{
    CandidateSelectionOutcome, CandidateSelectionPoolPhaseMetrics, CandidateSelectionPoolStatus,
    CandidateSelectionSolution,
};
use crate::{
    BackendEvidence, BackendSlot, CandidateSelectionAssignmentsDisposition,
    CandidateSelectionCommonEvidence, CandidateSelectionResidualEvidence,
    CandidateSelectionSearchTermination, CandidateSelectionSearchWorkDisposition,
    CandidateSelectionStatus, CandidateSelectionTerminationDisposition, CpSolveBudget,
    StatusFamily,
};

#[path = "reports_validation/termination.rs"]
mod termination;
use termination::{validate_assignment_visits, validate_stop};

#[derive(
    Clone,
    Debug,
    Eq,
    Ord,
    PartialEq,
    PartialOrd,
    serde::Serialize,
    serde::Deserialize,
    thiserror::Error,
)]
/// Typed reason a candidate-selection terminal payload is incoherent.
pub enum OutcomeValidationError {
    /// Problem identity is empty.
    #[error("candidate-selection terminal requires a non-empty problem")]
    Identity,
    /// Requested solution count is zero.
    #[error("candidate-selection terminal requires a non-zero requested count")]
    RequestedCount,
    /// The outer capacity disagrees with the authoritative request evidence.
    #[error("candidate-selection capacity {declared} disagrees with request evidence {evidenced}")]
    PoolCapacityMismatch {
        /// Capacity carried by the outer report.
        declared: usize,
        /// Capacity carried by the request evidence.
        evidenced: usize,
    },
    /// A refusal names a different policy from the request that was made.
    #[error("candidate-selection refused policy {refused:?} but requested {requested:?}")]
    PoolPolicyMismatch {
        /// Policy in the authoritative request.
        requested: crate::CandidateSelectionPoolPolicy,
        /// Policy named by the refusal.
        refused: crate::CandidateSelectionPoolPolicy,
    },
    /// More solutions were retained than requested.
    #[error("candidate-selection terminal retained {retained} solutions for request {requested}")]
    RetainedBeyondRequest {
        /// Requested capacity.
        requested: usize,
        /// Retained solution count.
        retained: usize,
    },
    /// Observed count is lower than retained count.
    #[error("candidate-selection terminal observed {observed} solutions below retained {retained}")]
    ObservedBelowRetained {
        /// Reported observed count.
        observed: usize,
        /// Retained solution count.
        retained: usize,
    },
    /// Returned count disagrees with the solution payload.
    #[error(
        "candidate-selection terminal returned count {returned} disagrees with {solutions} solutions"
    )]
    ReturnedCount {
        /// Reported returned count.
        returned: usize,
        /// Actual solution payload count.
        solutions: usize,
    },
    /// Solution ranks are not the canonical zero-based sequence.
    #[error("candidate-selection terminal rank sequence is not canonical")]
    RankSequence,
    /// Unsupported terminal fields contradict the unsupported state.
    #[error(
        "unsupported candidate-selection terminal must have one typed cause and no work or solutions"
    )]
    UnsupportedShape,
    /// Infeasible terminal retained or observed a solution.
    #[error("infeasible candidate-selection terminal must not retain solutions")]
    InfeasibleShape,
    /// Common evidence contains the same field more than once.
    #[error("candidate-selection terminal evidence repeats a common field")]
    DuplicateEvidence,
    /// Outer fields disagree with serialized evidence.
    #[error("candidate-selection terminal evidence carries a mismatched backend")]
    MismatchedEvidence,
    /// Mandatory common evidence is absent.
    #[error("candidate-selection terminal is missing typed common evidence")]
    MissingCommonEvidence,
    /// Unsupported presentation disagrees with its typed cause.
    #[error("unsupported candidate-selection reason does not match its typed cause")]
    UnsupportedReason,
    /// The reported pool status disagrees with the validated outcome.
    #[error("candidate-selection pool status {declared:?} disagrees with {expected:?}")]
    PoolStatusMismatch {
        /// Pool status on the report.
        declared: CandidateSelectionPoolStatus,
        /// Pool status derived from the validated result.
        expected: CandidateSelectionPoolStatus,
    },
    /// The reported status cannot be justified by the actual stop.
    #[error("candidate-selection status {status:?} is incompatible with stop {termination:?}")]
    TerminalStatus {
        /// Solver status family.
        status: StatusFamily,
        /// Producer's stop disposition.
        termination: CandidateSelectionTerminationDisposition,
    },
    /// The reported budget stop cannot occur under the declared request budget.
    #[error("candidate-selection stop {termination:?} is incompatible with budget {budget:?}")]
    TerminalBudget {
        /// Declared solve budget.
        budget: CpSolveBudget,
        /// Producer's stop and limit.
        termination: CandidateSelectionSearchTermination,
    },
    /// Goal completion on a full pool report needs one distinct omitted solution.
    #[error(
        "candidate-selection goal observed {observed} assignments for capacity {capacity}, with no omission witness"
    )]
    GoalWithoutOmission {
        /// Requested pool capacity.
        capacity: u64,
        /// Count of witnessed distinct assignments.
        observed: u64,
    },
    /// The retained pool repeated an assignment under a different rank.
    #[error("candidate-selection assignment at rank {repeated_rank} repeats rank {first_rank}")]
    RepeatedRetainedAssignment {
        /// First retained occurrence of this assignment.
        first_rank: u64,
        /// Repeated retained occurrence of the same assignment.
        repeated_rank: u64,
    },
    /// A feasible terminal retained no assignment.
    #[error(
        "candidate-selection feasible result retained no assignment after observing {observed}"
    )]
    FeasibleWithoutAssignment {
        /// Witnessed distinct assignments reported by the backend.
        observed: u64,
    },
    /// Distinct observed assignments cannot exceed the number visited.
    #[error(
        "candidate-selection terminal observed {observed} assignments after visiting {visited}"
    )]
    ObservedBeyondVisited {
        /// Distinct observed assignments.
        observed: u64,
        /// Number of assignments visited.
        visited: u64,
    },
    /// The assignment budget stop disagrees with the reported completed visits.
    #[error("candidate-selection assignment limit {limit} stopped after {visited} visits")]
    AssignmentStopCount {
        /// Limit the backend reports as exhausted.
        limit: std::num::NonZeroU64,
        /// Number of assignments visited.
        visited: u64,
    },
    /// The transported visit count disagrees with the reported search work.
    #[error(
        "candidate-selection work counted {completed} assignments but report declared {reported:?}"
    )]
    AssignmentsAgainstWork {
        /// Number recorded by the work owner.
        completed: u64,
        /// Number stated separately in the report, if present.
        reported: Option<u64>,
    },
}

pub(super) struct TerminalPayload {
    problem: String,
    common: CandidateSelectionCommonEvidence,
    status: CandidateSelectionStatus,
    pool_status: CandidateSelectionPoolStatus,
    requested_count: usize,
    observed_solutions: usize,
    deduplicated_count: usize,
    assignments_visited: Option<u64>,
    solutions: Vec<CandidateSelectionSolution>,
    pool_metrics: Option<CandidateSelectionPoolPhaseMetrics>,
    residual_evidence: CandidateSelectionResidualEvidence,
}

#[derive(bon::Builder)]
pub(super) struct TerminalPayloadDraft {
    problem: String,
    backend: BackendSlot,
    status: CandidateSelectionStatus,
    pool_status: CandidateSelectionPoolStatus,
    requested_count: usize,
    observed_solutions: usize,
    deduplicated_count: usize,
    assignments_visited: Option<u64>,
    solutions: Vec<CandidateSelectionSolution>,
    evidence: Vec<BackendEvidence>,
    pool_metrics: Option<CandidateSelectionPoolPhaseMetrics>,
    #[builder(default)]
    view: TerminalView,
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(super) enum TerminalView {
    #[default]
    FullPool,
    SingleResult,
}

impl TryFrom<TerminalPayloadDraft> for TerminalPayload {
    type Error = OutcomeValidationError;

    #[expect(
        clippy::too_many_lines,
        reason = "terminal cardinality and evidence laws remain co-located"
    )]
    fn try_from(draft: TerminalPayloadDraft) -> Result<Self, Self::Error> {
        let TerminalPayloadDraft {
            problem,
            backend,
            status,
            pool_status,
            requested_count,
            observed_solutions,
            deduplicated_count,
            assignments_visited,
            solutions,
            evidence,
            pool_metrics,
            view,
        } = draft;
        if problem.is_empty() {
            return Err(OutcomeValidationError::Identity);
        }
        if requested_count == 0 {
            return Err(OutcomeValidationError::RequestedCount);
        }
        let retained = solutions.len();
        if retained > requested_count {
            return Err(OutcomeValidationError::RetainedBeyondRequest {
                requested: requested_count,
                retained,
            });
        }
        if observed_solutions < retained {
            return Err(OutcomeValidationError::ObservedBelowRetained {
                observed: observed_solutions,
                retained,
            });
        }
        if !solutions.iter().enumerate().all(|(rank, solution)| {
            u64::try_from(rank).is_ok_and(|portable_rank| solution.rank == portable_rank)
        }) {
            return Err(OutcomeValidationError::RankSequence);
        }
        validate_distinct_assignments(&solutions)?;
        validate_evidence(backend, &status, &evidence)?;
        let (common, residual_evidence) = parse_common_evidence(backend, evidence)?.into_parts();
        if requested_count != common.pool_request().capacity().get() {
            return Err(OutcomeValidationError::PoolCapacityMismatch {
                declared: requested_count,
                evidenced: common.pool_request().capacity().get(),
            });
        }
        if let CandidateSelectionStatus::Unsupported { reason } = &status {
            let (cause, _remaining) = residual_evidence
                .clone()
                .split_terminal_cause(backend)
                .map_err(|_cause_error| OutcomeValidationError::UnsupportedShape)?;
            if *reason != cause.to_string() {
                return Err(OutcomeValidationError::UnsupportedReason);
            }
            if let crate::CandidateSelectionTerminalCause::UnsupportedPoolPolicy { policy } = cause
                && policy != common.pool_request().policy()
            {
                return Err(OutcomeValidationError::PoolPolicyMismatch {
                    requested: common.pool_request().policy(),
                    refused: policy,
                });
            }
        }
        validate_stop(&common, status.family(), observed_solutions, view)?;
        let common_assignments = match common.assignments() {
            CandidateSelectionAssignmentsDisposition::Available(count) => Some(count),
            CandidateSelectionAssignmentsDisposition::Unavailable => None,
        };
        if assignments_visited != common_assignments {
            return Err(OutcomeValidationError::MismatchedEvidence);
        }
        validate_assignment_visits(common_assignments, observed_solutions, common.termination())?;
        match &status {
            CandidateSelectionStatus::Unsupported { reason }
                if reason.is_empty()
                    || pool_status != CandidateSelectionPoolStatus::Unsupported
                    || retained != 0
                    || observed_solutions != 0
                    || assignments_visited.is_some()
                    || !matches!(
                        common.search_work(),
                        CandidateSelectionSearchWorkDisposition::NotStarted
                    )
                    || pool_metrics.is_some() =>
            {
                return Err(OutcomeValidationError::UnsupportedShape);
            }
            CandidateSelectionStatus::Infeasible if retained != 0 || observed_solutions != 0 => {
                return Err(OutcomeValidationError::InfeasibleShape);
            }
            CandidateSelectionStatus::Optimal if requested_count == 1 && retained != 1 => {
                return Err(OutcomeValidationError::RetainedBeyondRequest {
                    requested: 1,
                    retained,
                });
            }
            CandidateSelectionStatus::Optimal if requested_count > 1 => {
                if observed_solutions == 0 {
                    return Err(OutcomeValidationError::UnsupportedShape);
                }
                if matches!(pool_status, CandidateSelectionPoolStatus::Truncated)
                    && retained != requested_count
                {
                    return Err(OutcomeValidationError::ReturnedCount {
                        returned: retained,
                        solutions: requested_count,
                    });
                }
                if matches!(pool_status, CandidateSelectionPoolStatus::Exhausted)
                    && retained != observed_solutions
                {
                    return Err(OutcomeValidationError::ReturnedCount {
                        returned: retained,
                        solutions: observed_solutions,
                    });
                }
            }
            CandidateSelectionStatus::Feasible if retained == 0 => {
                return Err(OutcomeValidationError::FeasibleWithoutAssignment {
                    observed: u64::try_from(observed_solutions).unwrap_or(u64::MAX),
                });
            }
            CandidateSelectionStatus::Unsupported { .. }
            | CandidateSelectionStatus::Infeasible
            | CandidateSelectionStatus::Optimal
            | CandidateSelectionStatus::Feasible
            | CandidateSelectionStatus::Unknown => {}
        }
        let expected = pool_status_for(status.family(), requested_count, observed_solutions);
        if pool_status != expected {
            return Err(OutcomeValidationError::PoolStatusMismatch {
                declared: pool_status,
                expected,
            });
        }
        Ok(Self {
            problem,
            common,
            status,
            pool_status,
            requested_count,
            observed_solutions,
            deduplicated_count,
            assignments_visited,
            solutions,
            pool_metrics,
            residual_evidence,
        })
    }
}

fn validate_distinct_assignments(
    solutions: &[CandidateSelectionSolution],
) -> Result<(), OutcomeValidationError> {
    if solutions.len() <= 1 {
        return Ok(());
    }
    let mut by_assignment: Vec<_> = solutions.iter().collect();
    by_assignment.sort_unstable_by(|left, right| {
        left.assignment
            .choices
            .cmp(&right.assignment.choices)
            .then_with(|| left.rank.cmp(&right.rank))
    });
    if let Some([first, repeated]) = by_assignment
        .array_windows()
        .find(|[left, right]| left.assignment == right.assignment)
    {
        return Err(OutcomeValidationError::RepeatedRetainedAssignment {
            first_rank: first.rank,
            repeated_rank: repeated.rank,
        });
    }
    Ok(())
}

impl From<TerminalPayload> for CandidateSelectionOutcome {
    fn from(payload: TerminalPayload) -> Self {
        Self {
            problem: payload.problem,
            common: payload.common,
            residual_evidence: payload.residual_evidence,
            status: payload.status,
            pool_status: payload.pool_status,
            requested_count: payload.requested_count,
            observed_solutions: payload.observed_solutions,
            deduplicated_count: payload.deduplicated_count,
            assignments_visited: payload.assignments_visited,
            solutions: payload.solutions,
            pool_metrics: payload.pool_metrics,
        }
    }
}

fn validate_evidence(
    backend: BackendSlot,
    status: &CandidateSelectionStatus,
    evidence: &[BackendEvidence],
) -> Result<(), OutcomeValidationError> {
    let mut terminal_cause_count = 0_usize;
    for item in evidence {
        if matches!(
            item.identity(),
            crate::backend_evidence::BackendEvidenceIdentity::Backend(item_backend)
                if item_backend != backend
        ) {
            return Err(OutcomeValidationError::MismatchedEvidence);
        }
        terminal_cause_count += usize::from(item.is_candidate_selection_terminal_cause());
    }
    if terminal_cause_count > 1 {
        return Err(OutcomeValidationError::DuplicateEvidence);
    }
    if matches!(status, CandidateSelectionStatus::Unsupported { .. }) && terminal_cause_count != 1 {
        return Err(OutcomeValidationError::UnsupportedShape);
    }
    Ok(())
}
