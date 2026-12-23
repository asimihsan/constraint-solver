// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Engine-owned closure of candidate execution outcomes.

use std::sync::Arc;

use crate::event::{
    ContractViolation, EventRecorder, ExhaustedCause, ExhaustedTransaction, LifecycleEvent,
    PassCause, PassedTransaction, PolicyState, StateOccurrence, TransactionEvent,
    TransactionOrdinal, TransactionOutcome, UnavailableActionEvidence,
};
use crate::proposal::ProposalTerminalFacts;
use crate::search::{CandidateFacts, Problem, Propose};
use crate::work::PhaseWorkVector;

use super::{
    AcceptedTransaction, Engine, TerminalCause, TransactionRan, accepted, candidate, terminal,
};

pub(super) struct CandidateContext<P: Problem> {
    transaction: TransactionOrdinal,
    started_from: StateOccurrence<P::StateKey>,
    inventory: Arc<P::Inventory>,
    unavailable: Vec<UnavailableActionEvidence<P>>,
    selected_operator: Option<crate::portfolio::SelectedOperatorEvidence>,
}

impl<P: Problem> CandidateContext<P> {
    pub(super) fn new(
        transaction: TransactionOrdinal,
        started_from: StateOccurrence<P::StateKey>,
        inventory: Arc<P::Inventory>,
        unavailable: Vec<UnavailableActionEvidence<P>>,
        selected_operator: Option<crate::portfolio::SelectedOperatorEvidence>,
    ) -> Self {
        Self {
            transaction,
            started_from,
            inventory,
            unavailable,
            selected_operator,
        }
    }
}

pub(super) fn finish_candidate<Configuration, P, Proposer, Policy, Recorder>(
    engine: &mut Engine<Configuration, P, Proposer, Policy, Recorder>,
    context: CandidateContext<P>,
    result: candidate::CandidateRun<P>,
) -> TransactionRan<P>
where
    Configuration: Clone + Eq,
    P: Problem,
    Policy: PolicyState<Configuration, P>,
    Proposer: Propose<P, PolicyView = Policy::View>,
    Recorder: EventRecorder<Configuration, P>,
{
    let CandidateContext {
        transaction,
        started_from,
        inventory,
        unavailable,
        selected_operator,
    } = context;
    match result {
        candidate::CandidateRun::Accepted {
            facts,
            candidate_occurrence,
            state,
            evaluation,
            receipt,
            remaining,
        } => accepted::finish_accepted(
            engine,
            AcceptedTransaction {
                transaction,
                started_from,
                inventory,
                unavailable,
                selected_operator,
                facts,
                candidate_occurrence,
                state,
                evaluation,
                receipt,
                remaining,
            },
        ),
        candidate::CandidateRun::Failed {
            facts,
            candidate_occurrence,
            evaluation,
            error,
            receipt,
            remaining,
        } => finish_failed_candidate(
            engine,
            CandidateContext {
                transaction,
                started_from,
                inventory,
                unavailable,
                selected_operator,
            },
            FailedCandidate {
                facts,
                candidate_occurrence,
                evaluation,
                error,
                receipt,
                remaining,
            },
        ),
        candidate::CandidateRun::Invalid {
            facts,
            state,
            error,
            terminal,
        } => finish_invalid_candidate(
            engine,
            CandidateContext {
                transaction,
                started_from,
                inventory,
                unavailable,
                selected_operator,
            },
            InvalidCandidate {
                facts,
                state,
                error,
                terminal,
            },
        ),
        candidate::CandidateRun::Accounting { terminal }
        | candidate::CandidateRun::Stopped { terminal } => terminal::finish_terminal(
            engine,
            transaction,
            started_from,
            *terminal,
            unavailable,
            selected_operator,
        ),
    }
}

struct FailedCandidate<P: Problem> {
    facts: CandidateFacts<P>,
    candidate_occurrence: StateOccurrence<P::StateKey>,
    evaluation: P::Evaluation,
    error: P::FinalValidationError,
    receipt: PhaseWorkVector<P::Work>,
    remaining: crate::work::PhaseWorkRemaining<P::Work>,
}

fn finish_failed_candidate<Configuration, P, Proposer, Policy, Recorder>(
    engine: &mut Engine<Configuration, P, Proposer, Policy, Recorder>,
    context: CandidateContext<P>,
    failed: FailedCandidate<P>,
) -> TransactionRan<P>
where
    Configuration: Clone + Eq,
    P: Problem,
    Policy: PolicyState<Configuration, P>,
    Proposer: Propose<P, PolicyView = Policy::View>,
    Recorder: EventRecorder<Configuration, P>,
{
    let event = TransactionEvent {
        transaction: context.transaction,
        started_from: context.started_from,
        inventory: context.inventory,
        unavailable: context.unavailable,
        selected_operator: context.selected_operator,
        outcome: TransactionOutcome::Passed(PassedTransaction::Materialized(
            crate::event::MaterializedPass {
                iteration: engine.spend(),
                cause: PassCause::PhaseFailed,
                final_validation_failure: Some(crate::event::FinalValidationFailure {
                    candidate_facts: failed.facts,
                    candidate_state: failed.candidate_occurrence,
                    evaluation: failed.evaluation,
                    error: failed.error,
                }),
            },
        )),
        phase_work: Some(failed.receipt),
        terminal: None,
        remaining: failed.remaining.clone(),
    };
    engine.restore_phase_work(failed.remaining);
    engine.record_event(LifecycleEvent::Transaction(Box::new(event)));
    TransactionRan::Charged
}

struct InvalidCandidate<P: Problem> {
    facts: CandidateFacts<P>,
    state: P::State,
    error: crate::search::CandidateValidationError<P>,
    terminal: Box<ProposalTerminalFacts<P>>,
}

fn finish_invalid_candidate<Configuration, P, Proposer, Policy, Recorder>(
    engine: &mut Engine<Configuration, P, Proposer, Policy, Recorder>,
    context: CandidateContext<P>,
    invalid_candidate: InvalidCandidate<P>,
) -> TransactionRan<P>
where
    Configuration: Clone + Eq,
    P: Problem,
    Policy: PolicyState<Configuration, P>,
    Proposer: Propose<P, PolicyView = Policy::View>,
    Recorder: EventRecorder<Configuration, P>,
{
    let invalid = crate::event::InvalidCandidateSubmission {
        current: context.started_from.clone(),
        attempted: candidate::attempted(&invalid_candidate.facts),
        submitted_state_key: engine.problem.state_key(&invalid_candidate.state).clone(),
        error: invalid_candidate.error,
    };
    let remaining = invalid_candidate.terminal.remaining().clone();
    let event = TransactionEvent {
        transaction: context.transaction,
        started_from: context.started_from,
        inventory: context.inventory,
        unavailable: context.unavailable,
        selected_operator: context.selected_operator,
        outcome: TransactionOutcome::Exhausted(ExhaustedTransaction {
            cause: ExhaustedCause::InvalidCandidateSubmission(invalid.clone()),
        }),
        phase_work: None,
        terminal: Some(*invalid_candidate.terminal),
        remaining: remaining.clone(),
    };
    engine.restore_phase_work(remaining);
    engine.record_event(LifecycleEvent::Transaction(Box::new(event)));
    TransactionRan::Exhausted(TerminalCause::ContractViolation(
        ContractViolation::InvalidCandidateSubmission(invalid),
    ))
}
