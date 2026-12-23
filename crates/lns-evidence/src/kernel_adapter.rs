// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Adapter to the kernel's engine-owned `EventRecorder` trait.

use constraint_solver_lns as kernel;

mod proposal;
mod rejection;
mod work;
#[doc(hidden)]
pub use proposal::ProjectedProblem;
#[doc(hidden)]
pub use work::ProjectedPhase;
pub use work::{
    DefaultKernelEvidenceProjection, KernelEvidenceProblem, KernelEvidenceProjection,
    KernelLifecycleWork, ProjectedWorkSpec,
};

use crate::CandidateRelationsEvidence;
use crate::model::{
    ActionEvidence, AttemptedCandidateEvidence, CandidateEvidence, CandidateValidationError,
    DecisionOutcome, ExhaustionCause, FinalValidationFailureEvidence, PassCause, RunStartEvidence,
    StateEvidence, TerminalCause, TransactionEvidence, TransactionOutcome,
    UnavailableActionEvidence, UnavailableCause,
};
use crate::{AcceptancePolicyEvidence, EngineEvent, EventRecorder, RecorderError};

type EvidenceOutcome<P> = TransactionOutcome<
    <P as kernel::Problem>::ActionEvidence,
    <P as kernel::Problem>::CandidateEvidence,
    <P as kernel::Problem>::StateKey,
    <P as kernel::Problem>::Quality,
    <P as kernel::Problem>::RealizationValidationError,
    <P as ProjectedProblem>::FinalValidationErrorWire,
    CandidateRelationsEvidence<
        <P as ProjectedProblem>::RequestWire,
        <P as ProjectedProblem>::RealizedWire,
        <P as ProjectedProblem>::DecisionWire,
        <P as ProjectedProblem>::ValueWire,
    >,
    <P as ProjectedProblem>::EvaluationWire,
>;
type EvidenceExhaustion<P> = ExhaustionCause<
    <P as kernel::Problem>::ActionEvidence,
    <P as kernel::Problem>::CandidateEvidence,
    <P as kernel::Problem>::StateKey,
    <P as kernel::Problem>::RealizationValidationError,
>;
type EvidenceTerminalCause<P> = TerminalCause<
    <P as kernel::Problem>::ActionEvidence,
    <P as kernel::Problem>::CandidateEvidence,
    <P as kernel::Problem>::StateKey,
    <P as kernel::Problem>::RealizationValidationError,
>;

impl<Configuration, P> kernel::EventRecorder<Configuration, P>
    for EventRecorder<
        Configuration,
        P::Inventory,
        P::ActionEvidence,
        P::CandidateEvidence,
        P::StateKey,
        P::Quality,
        P::RealizationValidationError,
        <P as ProjectedProblem>::FinalValidationErrorWire,
        KernelLifecycleWork<P>,
        CandidateRelationsEvidence<
            <P as ProjectedProblem>::RequestWire,
            <P as ProjectedProblem>::RealizedWire,
            <P as ProjectedProblem>::DecisionWire,
            <P as ProjectedProblem>::ValueWire,
        >,
        <P as ProjectedProblem>::EvaluationWire,
    >
where
    Configuration: Clone,
    P: KernelEvidenceProblem + ProjectedProblem,
    P::Inventory: Clone,
    P::ActionEvidence: Clone + crate::EvidenceValue,
    P::CandidateEvidence: Clone + crate::EvidenceValue,
    P::StateKey: Clone + Eq + crate::EvidenceValue,
    P::Quality: Copy + Ord,
    P::RealizationValidationError: Clone,
    P::FinalValidationError: Clone + crate::EvidenceValue,
    P::Evaluation: Clone + crate::EvidenceValue,
    P::RequestAtom: crate::EvidenceValue,
    P::RealizedAtom: crate::EvidenceValue,
    P::DecisionAtom: crate::EvidenceValue,
    P::DecisionValue: crate::EvidenceValue,
{
    fn record(&mut self, event: &kernel::LifecycleEventFor<Configuration, P>) {
        let converted = match event {
            kernel::LifecycleEvent::Start(start) => {
                let acceptance = match AcceptancePolicyEvidence::try_from(&start.acceptance) {
                    Ok(acceptance) => acceptance,
                    Err(error) => {
                        self.record_error(RecorderError::InvalidAcceptanceHistory(error));
                        return;
                    }
                };
                EngineEvent::Start(RunStartEvidence {
                    run: crate::RunOrdinal::new(start.run.get()),
                    configuration: start.configuration.clone(),
                    inventory: (*start.inventory).clone(),
                    initial: state(&start.initial),
                    initial_score: start.initial_score,
                    budget_iterations: start.budget_iterations,
                    acceptance,
                    rng: start.rng.clone(),
                    phase_work: P::Projection::start(&start.setup_work, &start.phase_work_budget),
                })
            }
            kernel::LifecycleEvent::Transaction(transaction) => {
                EngineEvent::Transaction(TransactionEvidence {
                    transaction: crate::TransactionOrdinal::new(transaction.transaction.get()),
                    current: state(&transaction.started_from),
                    unavailable: transaction.unavailable.iter().map(unavailable).collect(),
                    selected_operator: transaction.selected_operator.as_ref().map(|selected| {
                        crate::SelectedOperatorEvidence {
                            ordinal: selected.ordinal().get(),
                            operator: selected.operator().as_str().to_owned(),
                            portfolio: selected
                                .portfolio()
                                .iter()
                                .map(|name| name.as_str().to_owned())
                                .collect(),
                            selection_rng: selected.selection_rng().cloned(),
                        }
                    }),
                    outcome: transaction_outcome(&transaction.outcome),
                    phase_work: P::Projection::transaction(transaction),
                })
            }
            kernel::LifecycleEvent::Terminal(terminal) => {
                EngineEvent::Terminal(crate::TerminalEventEvidence {
                    cause: terminal_cause(&terminal.cause),
                    iterations: terminal.iterations,
                    budget_remaining: terminal.budget_remaining,
                    rng: terminal.rng.clone(),
                    phase_work: P::Projection::terminal(terminal),
                })
            }
        };
        self.record(converted);
    }
}

fn state<Key: Clone>(value: &kernel::StateOccurrence<Key>) -> StateEvidence<Key> {
    StateEvidence {
        ordinal: crate::StateOrdinal::new(value.ordinal.get()),
        key: value.key.clone(),
    }
}

fn action<A: Clone>(ordinal: kernel::ActionOrdinal, value: &A) -> ActionEvidence<A> {
    ActionEvidence {
        ordinal: crate::ActionOrdinal::new(ordinal.get()),
        value: value.clone(),
    }
}

fn candidate<P: kernel::Problem>(
    value: &kernel::AttemptedCandidateEvidence<P>,
) -> CandidateEvidence<P::CandidateEvidence> {
    CandidateEvidence {
        action: crate::ActionOrdinal::new(value.action_ordinal.get()),
        ordinal: crate::CandidateOrdinal::new(value.candidate_ordinal.get()),
        value: value.candidate.clone(),
    }
}

fn attempted<P: kernel::Problem>(
    value: &kernel::AttemptedCandidateEvidence<P>,
) -> AttemptedCandidateEvidence<P::ActionEvidence, P::CandidateEvidence> {
    AttemptedCandidateEvidence {
        action: action(value.action_ordinal, &value.action),
        candidate: candidate(value),
    }
}

fn unavailable<P: kernel::Problem>(
    value: &kernel::UnavailableActionEvidence<P>,
) -> UnavailableActionEvidence<P::ActionEvidence> {
    UnavailableActionEvidence {
        action: action(value.action_ordinal, &value.action),
        cause: match value.cause {
            kernel::UnavailableCause::Inapplicable => UnavailableCause::Inapplicable,
            kernel::UnavailableCause::BackendUnavailable => UnavailableCause::BackendUnavailable,
        },
    }
}

fn transaction_outcome<P: ProjectedProblem>(
    event: &kernel::TransactionOutcome<P>,
) -> EvidenceOutcome<P> {
    match event {
        kernel::TransactionOutcome::Decided(decision_event) => TransactionOutcome::Decided {
            iteration: crate::IterationOrdinal::new(decision_event.iteration.get()),
            action: action(
                decision_event.attempted().action_ordinal(),
                decision_event.attempted().action(),
            ),
            candidate: candidate_from_facts::<P>(decision_event.attempted()),
            candidate_facts: proposal::full_relations_for_event::<P>(
                decision_event.candidate_facts.relations(),
            ),
            evaluation: P::evaluation(&decision_event.evaluation),
            state: state(&decision_event.candidate_state),
            candidate_score: decision_event.candidate_score,
            current: state(&decision_event.current),
            current_score: decision_event.current_score,
            best_score: decision_event.best_score,
            outcome: decision(decision_event.acceptance),
        },
        kernel::TransactionOutcome::Passed(pass_event) => TransactionOutcome::Passed {
            iteration: crate::IterationOrdinal::new(pass_event.iteration().get()),
            attempted: pass_event.attempted().map(attempted),
            cause: pass(pass_event.cause()),
            final_validation_failure: pass_event.final_validation_failure().as_ref().map(
                |failure| FinalValidationFailureEvidence {
                    attempted: attempted_from_facts::<P>(failure.candidate_facts.attempted()),
                    candidate_facts: proposal::full_relations_for_event::<P>(
                        failure.candidate_facts.relations(),
                    ),
                    candidate_state: state(&failure.candidate_state),
                    evaluation: P::evaluation(&failure.evaluation),
                    candidate_score: kernel::Evaluation::score(&failure.evaluation),
                    error: P::final_validation_error(&failure.error),
                },
            ),
        },
        kernel::TransactionOutcome::Exhausted(exhausted_event) => TransactionOutcome::Exhausted {
            cause: exhaustion(&exhausted_event.cause),
        },
    }
}

fn candidate_from_facts<P: kernel::Problem>(
    value: &kernel::CandidateAttemptFacts<P>,
) -> CandidateEvidence<P::CandidateEvidence> {
    CandidateEvidence {
        action: crate::ActionOrdinal::new(value.action_ordinal().get()),
        ordinal: crate::CandidateOrdinal::new(value.candidate_ordinal().get()),
        value: value.candidate().clone(),
    }
}

fn attempted_from_facts<P: kernel::Problem>(
    value: &kernel::CandidateAttemptFacts<P>,
) -> AttemptedCandidateEvidence<P::ActionEvidence, P::CandidateEvidence> {
    AttemptedCandidateEvidence {
        action: action(value.action_ordinal(), value.action()),
        candidate: candidate_from_facts::<P>(value),
    }
}

fn decision(value: kernel::AcceptanceOutcome) -> DecisionOutcome {
    match value {
        kernel::AcceptanceOutcome::NewBest => DecisionOutcome::NewBest,
        kernel::AcceptanceOutcome::ImprovedCurrent => DecisionOutcome::ImprovedCurrent,
        kernel::AcceptanceOutcome::AcceptedNonImproving => DecisionOutcome::AcceptedNonImproving,
        kernel::AcceptanceOutcome::Rejected => DecisionOutcome::Rejected,
    }
}

fn pass(value: kernel::PassCause) -> PassCause {
    match value {
        kernel::PassCause::PhasePassed => PassCause::PhasePassed,
        kernel::PassCause::PhaseFailed => PassCause::PhaseFailed,
        kernel::PassCause::PhaseUnavailable => PassCause::PhaseUnavailable,
    }
}

fn exhaustion<P: kernel::Problem>(value: &kernel::ExhaustedCause<P>) -> EvidenceExhaustion<P> {
    match value {
        kernel::ExhaustedCause::Proposer(kernel::ExhaustionCause::PhaseWorkExhausted) => {
            ExhaustionCause::PhaseWorkExhausted
        }
        kernel::ExhaustedCause::Proposer(kernel::ExhaustionCause::PhaseWorkAccountingRejected) => {
            ExhaustionCause::PhaseWorkAccountingRejected
        }
        kernel::ExhaustedCause::Proposer(kernel::ExhaustionCause::ProtocolRejected(
            protocol_cause,
        )) => ExhaustionCause::ProtocolRejected(protocol(*protocol_cause)),
        kernel::ExhaustedCause::InvalidCandidateSubmission(invalid_submission) => {
            ExhaustionCause::InvalidCandidateSubmission {
                current: state(&invalid_submission.current),
                action: action(
                    invalid_submission.attempted.action_ordinal,
                    &invalid_submission.attempted.action,
                ),
                candidate: candidate(&invalid_submission.attempted),
                submitted_state: invalid_submission.submitted_state_key.clone(),
                error: validation_error::<P>(invalid_submission.error.clone()),
            }
        }
    }
}

fn terminal_cause<P: kernel::Problem>(
    value: &kernel::TerminalCause<P>,
) -> EvidenceTerminalCause<P> {
    match value {
        kernel::TerminalCause::BudgetExhausted => TerminalCause::BudgetExhausted,
        kernel::TerminalCause::PhaseWorkExhausted { budget_remaining } => {
            TerminalCause::PhaseWorkExhausted {
                remaining: *budget_remaining,
            }
        }
        kernel::TerminalCause::PhaseWorkAccountingRejected { budget_remaining } => {
            TerminalCause::PhaseWorkAccountingRejected {
                remaining: *budget_remaining,
            }
        }
        kernel::TerminalCause::ContractViolation(
            kernel::ContractViolation::InvalidCandidateSubmission(invalid_submission),
        ) => TerminalCause::ContractViolation {
            current: state(&invalid_submission.current),
            action: action(
                invalid_submission.attempted.action_ordinal,
                &invalid_submission.attempted.action,
            ),
            candidate: candidate(&invalid_submission.attempted),
            submitted_state: invalid_submission.submitted_state_key.clone(),
            error: validation_error::<P>(invalid_submission.error.clone()),
        },
        kernel::TerminalCause::ContractViolation(kernel::ContractViolation::ProposalProtocol(
            protocol_cause,
        )) => TerminalCause::ProposalProtocol {
            cause: protocol(*protocol_cause),
        },
        kernel::TerminalCause::Abandoned { budget_remaining } => TerminalCause::Abandoned {
            remaining: *budget_remaining,
        },
        kernel::TerminalCause::FeasibilityReached { budget_remaining } => {
            TerminalCause::FeasibilityReached {
                remaining: *budget_remaining,
            }
        }
        kernel::TerminalCause::TargetReached { budget_remaining } => TerminalCause::TargetReached {
            remaining: *budget_remaining,
        },
        kernel::TerminalCause::Stagnated {
            budget_remaining,
            since_best,
        } => TerminalCause::Stagnated {
            remaining: *budget_remaining,
            since_best: *since_best,
        },
    }
}

fn validation_error<P: kernel::Problem>(
    value: kernel::CandidateValidationError<P>,
) -> CandidateValidationError<P::RealizationValidationError> {
    match value {
        kernel::CandidateValidationErrorData::Realization(error) => {
            CandidateValidationError::Realization(error)
        }
    }
}

fn protocol(value: kernel::ProtocolRejection) -> crate::ProtocolRejection {
    match value {
        kernel::ProtocolRejection::NestedOperatorPortfolio => {
            crate::ProtocolRejection::NestedOperatorPortfolio
        }
        kernel::ProtocolRejection::InvalidOperatorCapability => {
            crate::ProtocolRejection::InvalidOperatorCapability
        }
        kernel::ProtocolRejection::InvalidSelectionComposition => {
            crate::ProtocolRejection::InvalidSelectionComposition
        }
        kernel::ProtocolRejection::InvalidActionCapability => {
            crate::ProtocolRejection::InvalidActionCapability
        }
        kernel::ProtocolRejection::InvalidRequestedRelation => {
            crate::ProtocolRejection::InvalidRequestedRelation
        }
        kernel::ProtocolRejection::InvalidChangedRelation => {
            crate::ProtocolRejection::InvalidChangedRelation
        }
        kernel::ProtocolRejection::InvalidCandidateSubmission => {
            crate::ProtocolRejection::InvalidCandidateSubmission
        }
    }
}
