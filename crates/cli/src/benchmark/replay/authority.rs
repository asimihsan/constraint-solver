// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_core::{
    AssignmentCheckReport, BackendEvidence, CandidateSelectionPoolPolicy,
    CandidateSelectionProblem, CandidateSelectionSearchTermination, CandidateSelectionStatus,
    CandidateSelectionTerminalCause, CandidateSelectionTerminationDisposition, CheckerStatus,
    CpSolveBudget, DeterministicCandidateSelectionPoolReport, ExhaustedSearchCycleLimit,
    ProofStatus, SearchCycleLimits, check_candidate_selection_assignment,
};
use serde::Serialize;

use super::{BenchmarkCase, ReplayCaseError, ReplayCaseRequest, UnsupportedCause, observed_status};
use crate::benchmark::manifest::ExpectedStatus;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(in crate::benchmark) struct ReplayCaseReport {
    report: DeterministicCandidateSelectionPoolReport,
    assignment_checks: Vec<AssignmentCheckReport>,
    oracle: ReplayOracleCheck,
}

impl ReplayCaseReport {
    pub(super) const fn report(&self) -> &DeterministicCandidateSelectionPoolReport {
        &self.report
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum ReplayOracleCheck {
    NotRequested,
    ExhaustiveResult,
    CanonicalBudgetPrefix,
    BudgetStopOnly,
}

pub(super) fn check_report(
    case: &BenchmarkCase,
    request: &ReplayCaseRequest,
    problem: &CandidateSelectionProblem,
    report: DeterministicCandidateSelectionPoolReport,
    oracle: Option<&DeterministicCandidateSelectionPoolReport>,
) -> Result<(ReplayCaseReport, CheckerStatus), ReplayCaseError> {
    let status = observed_status(&report.status);
    if status != case.expected_status {
        return Err(ReplayCaseError::Status {
            case: case.case_id.clone(),
            observed: report.status,
            expected: case.expected_status,
        });
    }
    if report.pool_status != request.expected_pool_status {
        return Err(ReplayCaseError::PoolStatus {
            case: case.case_id.clone(),
            observed: report.pool_status,
            expected: request.expected_pool_status,
        });
    }

    let mut assignment_checks = Vec::with_capacity(report.solutions.len());
    for solution in &report.solutions {
        let checked = check_candidate_selection_assignment(
            problem,
            &solution.assignment,
            format!("{}/{}", case.case_id, solution.rank),
        );
        if !checked.valid
            || checked
                .score
                .as_ref()
                .is_none_or(|score| score.score != solution.score)
        {
            return Err(ReplayCaseError::Assignment {
                case: case.case_id.clone(),
                rank: solution.rank,
            });
        }
        assignment_checks.push(checked);
    }
    if matches!(
        status,
        ExpectedStatus::Satisfiable | ExpectedStatus::Unknown
    ) && !has_budget_stop(&report.evidence, request.budget)
    {
        return Err(ReplayCaseError::BudgetStop {
            case: case.case_id.clone(),
            budget: request.budget,
        });
    }
    if let Some(expected) = request.unsupported_cause
        && !has_unsupported_cause(&report.evidence, expected, request)
    {
        return Err(ReplayCaseError::UnsupportedEvidence {
            case: case.case_id.clone(),
            expected,
        });
    }

    let checked_oracle = match oracle {
        Some(reference) => compare_oracle(case, request, problem, &report, reference)?,
        None => ReplayOracleCheck::NotRequested,
    };
    let checked = if !assignment_checks.is_empty()
        || checked_oracle == ReplayOracleCheck::ExhaustiveResult
        || status == ExpectedStatus::Unsupported
    {
        CheckerStatus::Valid
    } else {
        CheckerStatus::NotRun
    };
    Ok((
        ReplayCaseReport {
            report,
            assignment_checks,
            oracle: checked_oracle,
        },
        checked,
    ))
}

fn compare_oracle(
    case: &BenchmarkCase,
    request: &ReplayCaseRequest,
    problem: &CandidateSelectionProblem,
    report: &DeterministicCandidateSelectionPoolReport,
    oracle: &DeterministicCandidateSelectionPoolReport,
) -> Result<ReplayOracleCheck, ReplayCaseError> {
    let mismatch = |comparison| ReplayCaseError::OracleMismatch {
        case: case.case_id.clone(),
        comparison,
    };
    if !matches!(
        oracle.status,
        CandidateSelectionStatus::Optimal | CandidateSelectionStatus::Infeasible
    ) {
        return Err(mismatch("complete reference"));
    }
    match report.status {
        CandidateSelectionStatus::Optimal | CandidateSelectionStatus::Infeasible => {
            if report.status != oracle.status
                || report.pool_status != oracle.pool_status
                || report.solutions != oracle.solutions
            {
                return Err(mismatch("ordered solutions and terminal status"));
            }
            Ok(ReplayOracleCheck::ExhaustiveResult)
        }
        CandidateSelectionStatus::Feasible | CandidateSelectionStatus::Unknown => {
            if request.pool.policy() != CandidateSelectionPoolPolicy::CanonicalAssignmentOrder
                || !problem.costs.is_empty()
                || !problem.tuple_costs.is_empty()
            {
                return Ok(ReplayOracleCheck::BudgetStopOnly);
            }
            if !oracle.solutions.starts_with(&report.solutions) {
                return Err(mismatch("objective-free canonical budget prefix"));
            }
            if report.solutions.is_empty() {
                return Ok(ReplayOracleCheck::BudgetStopOnly);
            }
            Ok(ReplayOracleCheck::CanonicalBudgetPrefix)
        }
        CandidateSelectionStatus::Unsupported { .. } => Err(mismatch("supported replay")),
    }
}

pub(super) const fn proof_status(verified: &ReplayCaseReport) -> ProofStatus {
    match (&verified.report.status, verified.oracle) {
        (CandidateSelectionStatus::Optimal, ReplayOracleCheck::ExhaustiveResult) => {
            ProofStatus::ProvenOptimal
        }
        (CandidateSelectionStatus::Infeasible, ReplayOracleCheck::ExhaustiveResult) => {
            ProofStatus::ProvenInfeasible
        }
        (CandidateSelectionStatus::Optimal | CandidateSelectionStatus::Feasible, _) => {
            ProofStatus::Feasible
        }
        (CandidateSelectionStatus::Unsupported { .. }, _) => ProofStatus::Unsupported,
        (CandidateSelectionStatus::Unknown | CandidateSelectionStatus::Infeasible, _) => {
            ProofStatus::Unknown
        }
    }
}

fn has_budget_stop(evidence: &[BackendEvidence], budget: CpSolveBudget) -> bool {
    let expected = match budget {
        CpSolveBudget::AssignmentLimit(limit) => {
            CandidateSelectionSearchTermination::AssignmentBudgetExhausted { limit }
        }
        CpSolveBudget::SearchCycleLimit(SearchCycleLimits::Total(limit)) => {
            CandidateSelectionSearchTermination::SearchCycleBudgetExhausted {
                exhausted: ExhaustedSearchCycleLimit::Total(limit),
            }
        }
        CpSolveBudget::Unbounded
        | CpSolveBudget::TimeLimit(_)
        | CpSolveBudget::SearchCycleLimit(SearchCycleLimits::Split { .. }) => return false,
    };
    evidence.iter().any(|event| {
        matches!(
            event,
            BackendEvidence::CandidateSelectionSearchTermination {
                disposition: CandidateSelectionTerminationDisposition::Terminated(observed), ..
            } if *observed == expected
        )
    })
}

fn has_unsupported_cause(
    evidence: &[BackendEvidence],
    expected: UnsupportedCause,
    request: &ReplayCaseRequest,
) -> bool {
    let not_started = evidence.iter().any(|event| {
        matches!(
            event,
            BackendEvidence::CandidateSelectionSearchTermination {
                disposition: CandidateSelectionTerminationDisposition::NotStarted,
                ..
            }
        )
    });
    not_started
        && evidence.iter().any(|event| {
            let BackendEvidence::CandidateSelectionTerminalCause { cause, .. } = event else {
                return false;
            };
            match (expected, cause) {
                (
                    UnsupportedCause::Budget,
                    CandidateSelectionTerminalCause::UnsupportedBudget { budget },
                ) => *budget == request.budget,
                (
                    UnsupportedCause::PoolPolicy,
                    CandidateSelectionTerminalCause::UnsupportedPoolPolicy { policy },
                ) => *policy == request.pool.policy(),
                (
                    UnsupportedCause::NegativeUnaryContribution,
                    CandidateSelectionTerminalCause::NegativeUnaryContribution { .. },
                )
                | (
                    UnsupportedCause::NegativeTupleContribution,
                    CandidateSelectionTerminalCause::NegativeTupleContribution { .. },
                ) => true,
                _ => false,
            }
        })
}
