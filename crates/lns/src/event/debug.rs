// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use std::fmt::{Debug, Formatter, Result};

use crate::lifecycle::TerminalCause;
use crate::search::Problem;

use super::{
    CandidateDecisionEvidence, ContractViolation, ExhaustedCause, ExhaustedTransaction,
    InvalidCandidateSubmission, LifecycleEvent, PassedTransaction, RunStart, TerminalEvent,
    TransactionEvent, TransactionOutcome, UnavailableActionEvidence,
};

type DebugStruct<'formatter, 'builder> = std::fmt::DebugStruct<'formatter, 'builder>;

fn attempted<P>(
    value: &super::AttemptedCandidateEvidence<P>,
    formatter: &mut Formatter<'_>,
) -> Result
where
    P: Problem,
    P::ActionEvidence: Debug,
    P::CandidateEvidence: Debug,
{
    formatter
        .debug_struct("AttemptedCandidateEvidence")
        .field("action_ordinal", &value.action_ordinal)
        .field("action", &value.action)
        .field("candidate_ordinal", &value.candidate_ordinal)
        .field("candidate", &value.candidate)
        .finish()
}

impl<P> Debug for super::AttemptedCandidateEvidence<P>
where
    P: Problem,
    P::ActionEvidence: Debug,
    P::CandidateEvidence: Debug,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        attempted(self, f)
    }
}

impl<P> Debug for UnavailableActionEvidence<P>
where
    P: Problem,
    P::ActionEvidence: Debug,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        f.debug_struct("UnavailableActionEvidence")
            .field("action_ordinal", &self.action_ordinal)
            .field("action", &self.action)
            .field("cause", &self.cause)
            .finish()
    }
}

impl<P> Debug for CandidateDecisionEvidence<P>
where
    P: Problem,
    P::ActionEvidence: Debug,
    P::CandidateEvidence: Debug,
    P::StateKey: Debug,
    P::Quality: Debug,
    P::RealizationValidationError: Debug,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        f.debug_struct("CandidateDecisionEvidence")
            .field("iteration", &self.iteration)
            .field("attempted", &self.attempted())
            .field("candidate_facts", &"<typed candidate facts>")
            .field("evaluation", &"<authoritative evaluation>")
            .field("candidate_state", &self.candidate_state)
            .field("candidate_score", &self.candidate_score)
            .field("acceptance", &self.acceptance)
            .field("current", &self.current)
            .field("current_score", &self.current_score)
            .field("best_score", &self.best_score)
            .finish()
    }
}

impl<P> Debug for PassedTransaction<P>
where
    P: Problem,
    P::ActionEvidence: Debug,
    P::CandidateEvidence: Debug,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        f.debug_struct("PassedTransaction")
            .field("iteration", &self.iteration())
            .field("attempted", &self.attempted())
            .field("cause", &self.cause())
            .field(
                "final_validation_failure",
                &"<typed final-validation evidence>",
            )
            .finish()
    }
}

impl<P> Debug for InvalidCandidateSubmission<P>
where
    P: Problem,
    P::ActionEvidence: Debug,
    P::CandidateEvidence: Debug,
    P::StateKey: Debug,
    P::RealizationValidationError: Debug,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        f.debug_struct("InvalidCandidateSubmission")
            .field("current", &self.current)
            .field("attempted", &self.attempted)
            .field("submitted_state_key", &self.submitted_state_key)
            .field("error", &self.error)
            .finish()
    }
}

impl<P> Debug for ExhaustedCause<P>
where
    P: Problem,
    P::ActionEvidence: Debug,
    P::CandidateEvidence: Debug,
    P::StateKey: Debug,
    P::RealizationValidationError: Debug,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        match self {
            Self::Proposer(cause) => f.debug_tuple("Proposer").field(cause).finish(),
            Self::InvalidCandidateSubmission(invalid) => f
                .debug_tuple("InvalidCandidateSubmission")
                .field(invalid)
                .finish(),
        }
    }
}

impl<P> Debug for ExhaustedTransaction<P>
where
    P: Problem,
    P::ActionEvidence: Debug,
    P::CandidateEvidence: Debug,
    P::StateKey: Debug,
    P::RealizationValidationError: Debug,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        f.debug_struct("ExhaustedTransaction")
            .field("cause", &self.cause)
            .finish()
    }
}

impl<P> Debug for ContractViolation<P>
where
    P: Problem,
    P::ActionEvidence: Debug,
    P::CandidateEvidence: Debug,
    P::StateKey: Debug,
    P::RealizationValidationError: Debug,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        match self {
            Self::InvalidCandidateSubmission(invalid) => f
                .debug_tuple("InvalidCandidateSubmission")
                .field(invalid)
                .finish(),
            Self::ProposalProtocol(cause) => {
                f.debug_tuple("ProposalProtocol").field(cause).finish()
            }
        }
    }
}

impl<P> Debug for TransactionOutcome<P>
where
    P: Problem,
    P::ActionEvidence: Debug,
    P::CandidateEvidence: Debug,
    P::StateKey: Debug,
    P::Quality: Debug,
    P::RealizationValidationError: Debug,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        match self {
            Self::Decided(value) => f.debug_tuple("Decided").field(value).finish(),
            Self::Passed(value) => f.debug_tuple("Passed").field(value).finish(),
            Self::Exhausted(value) => f.debug_tuple("Exhausted").field(value).finish(),
        }
    }
}

impl<P> Debug for TransactionEvent<P>
where
    P: Problem,
    P::Inventory: Debug,
    P::ActionEvidence: Debug,
    P::CandidateEvidence: Debug,
    P::StateKey: Debug,
    P::Quality: Debug,
    P::RealizationValidationError: Debug,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        f.debug_struct("TransactionEvent")
            .field("transaction", &self.transaction)
            .field("started_from", &self.started_from)
            .field("inventory", &self.inventory)
            .field("unavailable", &self.unavailable)
            .field("outcome", &self.outcome)
            .field("phase_work", &self.phase_work)
            .field("remaining", &self.remaining)
            .finish_non_exhaustive()
    }
}

impl<P> Debug for TerminalCause<P>
where
    P: Problem,
    P::ActionEvidence: Debug,
    P::CandidateEvidence: Debug,
    P::StateKey: Debug,
    P::RealizationValidationError: Debug,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        match self {
            Self::BudgetExhausted => f.write_str("BudgetExhausted"),
            Self::PhaseWorkExhausted { budget_remaining } => {
                terminal_budget(f.debug_struct("PhaseWorkExhausted"), *budget_remaining)
            }
            Self::PhaseWorkAccountingRejected { budget_remaining } => terminal_budget(
                f.debug_struct("PhaseWorkAccountingRejected"),
                *budget_remaining,
            ),
            Self::ContractViolation(cause) => {
                f.debug_tuple("ContractViolation").field(cause).finish()
            }
            Self::Abandoned { budget_remaining } => {
                terminal_budget(f.debug_struct("Abandoned"), *budget_remaining)
            }
            Self::FeasibilityReached { budget_remaining } => {
                terminal_budget(f.debug_struct("FeasibilityReached"), *budget_remaining)
            }
            Self::TargetReached { budget_remaining } => {
                terminal_budget(f.debug_struct("TargetReached"), *budget_remaining)
            }
            Self::Stagnated {
                budget_remaining,
                since_best,
            } => f
                .debug_struct("Stagnated")
                .field("budget_remaining", budget_remaining)
                .field("since_best", since_best)
                .finish(),
        }
    }
}

fn terminal_budget(mut builder: DebugStruct<'_, '_>, budget_remaining: u64) -> Result {
    builder
        .field("budget_remaining", &budget_remaining)
        .finish()
}

impl<Configuration, P> Debug for RunStart<Configuration, P>
where
    Configuration: Debug,
    P: Problem,
    P::Inventory: Debug,
    P::StateKey: Debug,
    P::Quality: Debug,
    P::RealizationValidationError: Debug,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        f.debug_struct("RunStart")
            .field("run", &self.run)
            .field("configuration", &self.configuration)
            .field("inventory", &self.inventory)
            .field("initial", &self.initial)
            .field("initial_score", &self.initial_score)
            .field("setup_work", &self.setup_work)
            .field("phase_work_budget", &self.phase_work_budget)
            .field("budget_iterations", &self.budget_iterations)
            .field("acceptance", &self.acceptance)
            .field("rng", &self.rng)
            .finish()
    }
}

impl<P> Debug for TerminalEvent<P>
where
    P: Problem,
    P::ActionEvidence: Debug,
    P::CandidateEvidence: Debug,
    P::StateKey: Debug,
    P::RealizationValidationError: Debug,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        f.debug_struct("TerminalEvent")
            .field("cause", &self.cause)
            .field("iterations", &self.iterations)
            .field("budget_remaining", &self.budget_remaining)
            .field("rng", &self.rng)
            .field("phase_work_budget", &self.phase_work_budget)
            .field("phase_work_remaining", &self.phase_work_remaining)
            .finish()
    }
}

impl<Configuration, P> Debug for LifecycleEvent<Configuration, P>
where
    Configuration: Debug,
    P: Problem,
    P::Inventory: Debug,
    P::ActionEvidence: Debug,
    P::CandidateEvidence: Debug,
    P::StateKey: Debug,
    P::Quality: Debug,
    P::RealizationValidationError: Debug,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        match self {
            Self::Start(value) => f.debug_tuple("Start").field(value).finish(),
            Self::Transaction(value) => f.debug_tuple("Transaction").field(value).finish(),
            Self::Terminal(value) => f.debug_tuple("Terminal").field(value).finish(),
        }
    }
}
