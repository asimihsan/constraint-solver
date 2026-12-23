// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Accepted-candidate state transition and event projection.

use crate::event::{
    AcceptanceOutcome, CandidateDecisionEvidence, EventRecorder, LifecycleEvent, PolicyState,
    TransactionEvent, TransactionOutcome,
};
use crate::search::{Evaluated, Problem, Propose};

use super::super::Engine;
use super::{AcceptedTransaction, TransactionRan};

pub(super) fn finish_accepted<Configuration, P, Proposer, Policy, Recorder>(
    engine: &mut Engine<Configuration, P, Proposer, Policy, Recorder>,
    accepted: AcceptedTransaction<P>,
) -> TransactionRan<P>
where
    Configuration: Clone + Eq,
    P: Problem,
    Policy: PolicyState<Configuration, P>,
    Proposer: Propose<P, PolicyView = Policy::View>,
    Recorder: EventRecorder<Configuration, P>,
{
    let AcceptedTransaction {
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
    } = accepted;
    let event_evaluation = evaluation.clone();
    let candidate = Evaluated::from_parts(state, evaluation);
    let candidate_score = candidate.score();
    let acceptance = engine.acceptance.observe(candidate_score);
    let iteration = engine.spend();
    match acceptance {
        AcceptanceOutcome::NewBest => {
            engine.best = candidate.clone();
            engine.current = candidate;
            engine.current_occurrence = candidate_occurrence.clone();
            engine.last_promotion_iteration = engine.iterations;
        }
        AcceptanceOutcome::ImprovedCurrent | AcceptanceOutcome::AcceptedNonImproving => {
            engine.current = candidate;
            engine.current_occurrence = candidate_occurrence.clone();
        }
        AcceptanceOutcome::Rejected => {}
    }
    let event = TransactionEvent {
        transaction,
        started_from,
        inventory,
        unavailable,
        selected_operator,
        outcome: TransactionOutcome::Decided(CandidateDecisionEvidence {
            iteration,
            candidate_facts: facts,
            evaluation: event_evaluation,
            candidate_state: candidate_occurrence,
            candidate_score,
            acceptance,
            current: engine.current_occurrence.clone(),
            current_score: engine.current.score(),
            best_score: engine.best.score(),
        }),
        phase_work: Some(receipt),
        terminal: None,
        remaining: remaining.clone(),
    };
    engine.restore_phase_work(remaining);
    engine.record_event(LifecycleEvent::Transaction(Box::new(event)));
    TransactionRan::Charged
}
