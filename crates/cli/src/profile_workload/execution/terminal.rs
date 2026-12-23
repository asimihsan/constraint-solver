// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Readable terminal results for registered workload runs.

use std::fmt::Debug;

use constraint_solver_example_lns_employee_scheduling::{ScheduleQuality, Shift};
use constraint_solver_lns::{
    CandidateValidationError, ContractViolation, NoQuality, Problem, TerminalCause, TerminalResult,
};

use super::super::{
    LnsCandidateValidationError, LnsProtocolRejection, LnsTerminalCause, LnsWorkloadTerminal,
    ScheduleShift, WorkloadQuality, WorkloadScore, WorkloadState, WorkloadTerminal,
};

pub(super) fn byte_terminal<Configuration, P, Policy, Recorder>(
    seed: u64,
    report: &TerminalResult<Configuration, P, Policy, Recorder>,
) -> WorkloadTerminal
where
    P: Problem<State = Vec<u8>, Quality = NoQuality>,
    P::StateKey: Debug,
    P::ActionEvidence: Debug,
    P::CandidateEvidence: Debug,
    P::RealizationValidationError: Debug,
{
    WorkloadTerminal::Lns(Box::new(LnsWorkloadTerminal {
        seed,
        iterations: report.iterations,
        budget_remaining: report.budget_remaining,
        best_score: WorkloadScore {
            violations: report.best.score().violations().get(),
            quality: WorkloadQuality::None,
        },
        best_state: WorkloadState::ByteAssignments(report.best.state().clone()),
        current_score: WorkloadScore {
            violations: report.current.score().violations().get(),
            quality: WorkloadQuality::None,
        },
        current_state: WorkloadState::ByteAssignments(report.current.state().clone()),
        rng_draws: report.rng.draws,
        cause: terminal_cause(&report.cause),
    }))
}

pub(super) fn schedule_terminal<Configuration, Policy, Recorder>(
    seed: u64,
    report: &TerminalResult<
        Configuration,
        constraint_solver_lns::CspProblem<Shift, ScheduleQuality>,
        Policy,
        Recorder,
    >,
) -> WorkloadTerminal {
    let best = report.best.score();
    let current = report.current.score();
    WorkloadTerminal::Lns(Box::new(LnsWorkloadTerminal {
        seed,
        iterations: report.iterations,
        budget_remaining: report.budget_remaining,
        best_score: WorkloadScore {
            violations: best.violations().get(),
            quality: schedule_quality(*best.quality()),
        },
        best_state: WorkloadState::Schedule(schedule_state(report.best.state())),
        current_score: WorkloadScore {
            violations: current.violations().get(),
            quality: schedule_quality(*current.quality()),
        },
        current_state: WorkloadState::Schedule(schedule_state(report.current.state())),
        rng_draws: report.rng.draws,
        cause: terminal_cause(&report.cause),
    }))
}

fn schedule_quality(quality: ScheduleQuality) -> WorkloadQuality {
    WorkloadQuality::EmployeeSchedule {
        worst_overshoot: quality.worst_overshoot,
        preference_violations: quality.preference_violations,
    }
}

fn schedule_state(state: &[Shift]) -> Vec<ScheduleShift> {
    state
        .iter()
        .map(|shift| match shift {
            Shift::Off => ScheduleShift::Off,
            Shift::Early => ScheduleShift::Early,
            Shift::Late => ScheduleShift::Late,
            Shift::Night => ScheduleShift::Night,
        })
        .collect()
}

fn terminal_cause<P>(cause: &TerminalCause<P>) -> LnsTerminalCause
where
    P: Problem,
    P::StateKey: Debug,
    P::ActionEvidence: Debug,
    P::CandidateEvidence: Debug,
    P::RealizationValidationError: Debug,
{
    match cause {
        TerminalCause::BudgetExhausted => LnsTerminalCause::BudgetExhausted,
        TerminalCause::PhaseWorkExhausted { budget_remaining } => {
            LnsTerminalCause::PhaseWorkExhausted {
                budget_remaining: *budget_remaining,
            }
        }
        TerminalCause::PhaseWorkAccountingRejected { budget_remaining } => {
            LnsTerminalCause::PhaseWorkAccountingRejected {
                budget_remaining: *budget_remaining,
            }
        }
        TerminalCause::ContractViolation(violation) => match violation {
            ContractViolation::InvalidCandidateSubmission(invalid) => {
                LnsTerminalCause::ContractViolation {
                    current_state_ordinal: invalid.current.ordinal.get(),
                    action_ordinal: invalid.attempted.action_ordinal.get(),
                    candidate_ordinal: invalid.attempted.candidate_ordinal.get(),
                    current_key: format!("{:?}", invalid.current.key),
                    action: format!("{:?}", invalid.attempted.action),
                    candidate: format!("{:?}", invalid.attempted.candidate),
                    submitted_state_key: format!("{:?}", invalid.submitted_state_key),
                    error: candidate_error::<P>(invalid.error.clone()),
                }
            }
            ContractViolation::ProposalProtocol(protocol_cause) => {
                LnsTerminalCause::ProposalProtocolViolation {
                    cause: protocol(*protocol_cause),
                }
            }
        },
        TerminalCause::Abandoned { budget_remaining } => LnsTerminalCause::Abandoned {
            budget_remaining: *budget_remaining,
        },
        TerminalCause::FeasibilityReached { budget_remaining } => {
            LnsTerminalCause::FeasibilityReached {
                budget_remaining: *budget_remaining,
            }
        }
        TerminalCause::TargetReached { budget_remaining } => LnsTerminalCause::TargetReached {
            budget_remaining: *budget_remaining,
        },
        TerminalCause::Stagnated {
            budget_remaining,
            since_best,
        } => LnsTerminalCause::Stagnated {
            budget_remaining: *budget_remaining,
            since_best: *since_best,
        },
    }
}

fn candidate_error<P: Problem>(error: CandidateValidationError<P>) -> LnsCandidateValidationError
where
    P::RealizationValidationError: Debug,
{
    match error {
        constraint_solver_lns::CandidateValidationErrorData::Realization(error) => {
            LnsCandidateValidationError::Realization {
                diagnostic: format!("{error:?}"),
            }
        }
    }
}

const fn protocol(value: constraint_solver_lns::ProtocolRejection) -> LnsProtocolRejection {
    match value {
        constraint_solver_lns::ProtocolRejection::NestedOperatorPortfolio => {
            LnsProtocolRejection::NestedOperatorPortfolio
        }
        constraint_solver_lns::ProtocolRejection::InvalidOperatorCapability => {
            LnsProtocolRejection::InvalidOperatorCapability
        }
        constraint_solver_lns::ProtocolRejection::InvalidSelectionComposition => {
            LnsProtocolRejection::InvalidSelectionComposition
        }
        constraint_solver_lns::ProtocolRejection::InvalidActionCapability => {
            LnsProtocolRejection::InvalidActionCapability
        }
        constraint_solver_lns::ProtocolRejection::InvalidRequestedRelation => {
            LnsProtocolRejection::InvalidRequestedRelation
        }
        constraint_solver_lns::ProtocolRejection::InvalidChangedRelation => {
            LnsProtocolRejection::InvalidChangedRelation
        }
        constraint_solver_lns::ProtocolRejection::InvalidCandidateSubmission => {
            LnsProtocolRejection::InvalidCandidateSubmission
        }
    }
}
