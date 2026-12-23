// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Engine projection of lossless proposal terminal evidence.

use std::sync::Arc;

use crate::event::{
    AttemptedCandidateEvidence, ContractViolation, EventRecorder, ExhaustedCause,
    ExhaustedTransaction, LifecycleEvent, MaterializedPass, PassCause, PassedTransaction,
    PolicyState, PreMaterializationPass, StateOccurrence, TransactionEvent, TransactionOrdinal,
    TransactionOutcome, UnavailableActionEvidence,
};
use crate::proposal::{ProposalProgressFacts, ProposalTerminalFacts};
use crate::search::{Problem, Propose};
use crate::work::PhaseStopClass;

use super::super::{Engine, TerminalCause};
use super::TransactionRan;

pub(super) fn finish_terminal<Configuration, P, Proposer, Policy, Recorder>(
    engine: &mut Engine<Configuration, P, Proposer, Policy, Recorder>,
    transaction: TransactionOrdinal,
    started_from: StateOccurrence<P::StateKey>,
    terminal: ProposalTerminalFacts<P>,
    unavailable: Vec<UnavailableActionEvidence<P>>,
    selected_operator: Option<crate::portfolio::SelectedOperatorEvidence>,
) -> TransactionRan<P>
where
    Configuration: Clone + Eq,
    P: Problem,
    Policy: PolicyState<Configuration, P>,
    Proposer: Propose<P, PolicyView = Policy::View>,
    Recorder: EventRecorder<Configuration, P>,
{
    let remaining = terminal.remaining().clone();
    let (outcome, phase_work, result) = match &terminal {
        ProposalTerminalFacts::AccountingRejected { rejection, .. } => {
            if let Some(cause) = rejection.protocol_rejection() {
                protocol_exhaustion(cause, None)
            } else {
                (
                    TransactionOutcome::Exhausted(ExhaustedTransaction {
                        cause: ExhaustedCause::Proposer(
                            crate::event::ExhaustionCause::PhaseWorkAccountingRejected,
                        ),
                    }),
                    None,
                    TransactionRan::Exhausted(TerminalCause::PhaseWorkAccountingRejected {
                        budget_remaining: engine.budget_remaining,
                    }),
                )
            }
        }
        ProposalTerminalFacts::OperatorSelectionAccountingRejected { .. } => protocol_exhaustion(
            crate::work::ProtocolRejection::InvalidOperatorCapability,
            None,
        ),
        ProposalTerminalFacts::SelectionCompositionRejected { receipt, .. } => (
            TransactionOutcome::Exhausted(ExhaustedTransaction {
                cause: ExhaustedCause::Proposer(crate::event::ExhaustionCause::ProtocolRejected(
                    crate::work::ProtocolRejection::InvalidSelectionComposition,
                )),
            }),
            Some(receipt.clone()),
            TransactionRan::Exhausted(TerminalCause::ContractViolation(
                ContractViolation::ProposalProtocol(
                    crate::work::ProtocolRejection::InvalidSelectionComposition,
                ),
            )),
        ),
        ProposalTerminalFacts::OperatorSelectionRejected { receipt, .. } => (
            TransactionOutcome::Exhausted(ExhaustedTransaction {
                cause: ExhaustedCause::Proposer(crate::event::ExhaustionCause::ProtocolRejected(
                    crate::work::ProtocolRejection::InvalidOperatorCapability,
                )),
            }),
            Some(receipt.clone()),
            TransactionRan::Exhausted(TerminalCause::ContractViolation(
                ContractViolation::ProposalProtocol(
                    crate::work::ProtocolRejection::InvalidOperatorCapability,
                ),
            )),
        ),
        ProposalTerminalFacts::Stopped {
            progress, receipt, ..
        } => classify_stop(engine, progress, receipt),
    };
    let event = TransactionEvent {
        transaction,
        started_from,
        inventory: Arc::clone(&engine.inventory),
        unavailable,
        selected_operator,
        outcome,
        phase_work,
        terminal: Some(terminal),
        remaining: remaining.clone(),
    };
    engine.restore_phase_work(remaining);
    engine.record_event(LifecycleEvent::Transaction(Box::new(event)));
    result
}

fn protocol_exhaustion<P: Problem>(
    cause: crate::work::ProtocolRejection,
    receipt: Option<crate::work::PhaseWorkVector<P::Work>>,
) -> StopProjection<P> {
    (
        TransactionOutcome::Exhausted(ExhaustedTransaction {
            cause: ExhaustedCause::Proposer(crate::event::ExhaustionCause::ProtocolRejected(cause)),
        }),
        receipt,
        TransactionRan::Exhausted(TerminalCause::ContractViolation(
            ContractViolation::ProposalProtocol(cause),
        )),
    )
}

type StopProjection<P> = (
    TransactionOutcome<P>,
    Option<crate::work::PhaseWorkVector<<P as Problem>::Work>>,
    TransactionRan<P>,
);

fn classify_stop<Configuration, P, Proposer, Policy, Recorder>(
    engine: &mut Engine<Configuration, P, Proposer, Policy, Recorder>,
    progress: &ProposalProgressFacts<P>,
    receipt: &crate::work::PhaseWorkVector<P::Work>,
) -> StopProjection<P>
where
    Configuration: Clone + Eq,
    P: Problem,
    Policy: PolicyState<Configuration, P>,
    Proposer: Propose<P, PolicyView = Policy::View>,
    Recorder: EventRecorder<Configuration, P>,
{
    let Some((_, stop)) = receipt.first_stop() else {
        return (
            TransactionOutcome::Exhausted(ExhaustedTransaction {
                cause: ExhaustedCause::Proposer(
                    crate::event::ExhaustionCause::PhaseWorkAccountingRejected,
                ),
            }),
            Some(receipt.clone()),
            TransactionRan::Exhausted(TerminalCause::PhaseWorkAccountingRejected {
                budget_remaining: engine.budget_remaining,
            }),
        );
    };
    match stop {
        PhaseStopClass::ExecutedPass => {
            charged_stop(engine, progress, receipt, PassCause::PhasePassed)
        }
        PhaseStopClass::ExecutedFailure => {
            charged_stop(engine, progress, receipt, PassCause::PhaseFailed)
        }
        PhaseStopClass::PreconditionUnavailable => {
            charged_stop(engine, progress, receipt, PassCause::PhaseUnavailable)
        }
        PhaseStopClass::AllowanceExhausted => (
            TransactionOutcome::Exhausted(ExhaustedTransaction {
                cause: ExhaustedCause::Proposer(crate::event::ExhaustionCause::PhaseWorkExhausted),
            }),
            Some(receipt.clone()),
            TransactionRan::Exhausted(TerminalCause::PhaseWorkExhausted {
                budget_remaining: engine.budget_remaining,
            }),
        ),
        PhaseStopClass::ProtocolRejected(cause) => (
            TransactionOutcome::Exhausted(ExhaustedTransaction {
                cause: ExhaustedCause::Proposer(crate::event::ExhaustionCause::ProtocolRejected(
                    cause,
                )),
            }),
            Some(receipt.clone()),
            TransactionRan::Exhausted(TerminalCause::ContractViolation(
                ContractViolation::ProposalProtocol(cause),
            )),
        ),
    }
}

fn charged_stop<Configuration, P, Proposer, Policy, Recorder>(
    engine: &mut Engine<Configuration, P, Proposer, Policy, Recorder>,
    progress: &ProposalProgressFacts<P>,
    receipt: &crate::work::PhaseWorkVector<P::Work>,
    cause: PassCause,
) -> StopProjection<P>
where
    Configuration: Clone + Eq,
    P: Problem,
    Policy: PolicyState<Configuration, P>,
    Proposer: Propose<P, PolicyView = Policy::View>,
    Recorder: EventRecorder<Configuration, P>,
{
    let iteration = engine.spend();
    let outcome = match progress {
        ProposalProgressFacts::Materialized { .. } => {
            PassedTransaction::Materialized(MaterializedPass {
                iteration,
                cause,
                final_validation_failure: None,
            })
        }
        ProposalProgressFacts::Unselected
        | ProposalProgressFacts::Selected { .. }
        | ProposalProgressFacts::Realized { .. }
        | ProposalProgressFacts::RepairConstructed { .. }
        | ProposalProgressFacts::Attempted { .. }
        | ProposalProgressFacts::InvalidAction { .. }
        | ProposalProgressFacts::InvalidRequestedRelation { .. }
        | ProposalProgressFacts::InvalidChangedRelation { .. } => {
            PassedTransaction::PreMaterialization(PreMaterializationPass {
                iteration,
                attempted: attempted_from_progress(progress),
                cause,
            })
        }
    };
    (
        TransactionOutcome::Passed(outcome),
        Some(receipt.clone()),
        TransactionRan::Charged,
    )
}

fn attempted_from_progress<P: Problem>(
    progress: &ProposalProgressFacts<P>,
) -> Option<AttemptedCandidateEvidence<P>> {
    match progress {
        ProposalProgressFacts::Attempted {
            action,
            ordinal,
            evidence,
            ..
        }
        | ProposalProgressFacts::InvalidChangedRelation {
            action,
            ordinal,
            evidence,
            ..
        } => Some(AttemptedCandidateEvidence {
            action_ordinal: action.action_ordinal,
            action: action.action.clone(),
            candidate_ordinal: *ordinal,
            candidate: evidence.clone(),
        }),
        ProposalProgressFacts::Materialized { attempted, .. } => Some(AttemptedCandidateEvidence {
            action_ordinal: attempted.action_ordinal(),
            action: attempted.action().clone(),
            candidate_ordinal: attempted.candidate_ordinal(),
            candidate: attempted.candidate().clone(),
        }),
        ProposalProgressFacts::Unselected
        | ProposalProgressFacts::Selected { .. }
        | ProposalProgressFacts::Realized { .. }
        | ProposalProgressFacts::RepairConstructed { .. }
        | ProposalProgressFacts::InvalidAction { .. }
        | ProposalProgressFacts::InvalidRequestedRelation { .. } => None,
    }
}
