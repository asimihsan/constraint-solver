// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Engine-owned candidate materialization and evaluation transitions.

use crate::event::StateOccurrence;
use crate::proposal::{AccountingRejectionFacts, ProposalProgressFacts, ProposalRoot};
use crate::search::{
    CandidateFacts, EvaluatedCandidateFactsData, EvaluatedState, EvaluationContext, Problem,
};
use crate::work::{EvaluationTransition, PhaseWorkVector, ValidationTransition};

use super::{assert_inventory, mint_state};

pub(super) enum CandidateRun<P: Problem> {
    Accepted {
        facts: CandidateFacts<P>,
        candidate_occurrence: StateOccurrence<P::StateKey>,
        state: P::State,
        evaluation: P::Evaluation,
        receipt: PhaseWorkVector<P::Work>,
        remaining: crate::work::PhaseWorkRemaining<P::Work>,
    },
    Failed {
        facts: CandidateFacts<P>,
        candidate_occurrence: StateOccurrence<P::StateKey>,
        evaluation: P::Evaluation,
        error: <P as Problem>::FinalValidationError,
        receipt: PhaseWorkVector<P::Work>,
        remaining: crate::work::PhaseWorkRemaining<P::Work>,
    },
    Invalid {
        facts: CandidateFacts<P>,
        state: P::State,
        error: crate::search::CandidateValidationError<P>,
        terminal: Box<crate::proposal::ProposalTerminalFacts<P>>,
    },
    Accounting {
        terminal: Box<crate::proposal::ProposalTerminalFacts<P>>,
    },
    Stopped {
        terminal: Box<crate::proposal::ProposalTerminalFacts<P>>,
    },
}

pub(super) fn mint_and_execute_candidate<P: Problem>(
    next_state: &mut u64,
    problem: &P,
    baseline_inventory: &P::Inventory,
    current: &EvaluatedState<P>,
    submission: crate::proposal::CandidateSubmission<'_, P>,
    expected_root: &ProposalRoot<'_, P>,
) -> CandidateRun<P> {
    let candidate_state = submission.state.clone();
    let candidate_occurrence =
        mint_state(next_state, problem, baseline_inventory, &candidate_state);
    execute_candidate(
        problem,
        baseline_inventory,
        current,
        submission,
        candidate_occurrence,
        expected_root,
    )
}

fn execute_candidate<P: Problem>(
    problem: &P,
    baseline_inventory: &P::Inventory,
    current: &EvaluatedState<P>,
    submission: crate::proposal::CandidateSubmission<'_, P>,
    candidate_occurrence: StateOccurrence<P::StateKey>,
    expected_root: &ProposalRoot<'_, P>,
) -> CandidateRun<P> {
    let crate::proposal::CandidateSubmission { facts, state, work } = submission;
    if let Err(error) = problem.validate_candidate_submission(current, &facts, &state) {
        assert_inventory(problem, baseline_inventory, "after candidate preflight");
        let stop =
            work.protocol_rejected(crate::work::ProtocolRejection::InvalidCandidateSubmission);
        let terminal = crate::proposal::ProposalTerminalFacts::Stopped {
            progress: candidate_progress(problem, &facts, state.clone(), candidate_occurrence),
            receipt: stop.receipt,
            remaining: stop.remaining,
        };
        return CandidateRun::Invalid {
            facts,
            state,
            error,
            terminal: Box::new(terminal),
        };
    }
    let (evaluation, evaluation_used) =
        problem.evaluate_with_work(&state, EvaluationContext::Transaction);
    assert_inventory(problem, baseline_inventory, "after candidate evaluation");
    let validation_stage = match work.complete(evaluation_used) {
        Ok(EvaluationTransition::Advanced(validation_stage)) => validation_stage,
        Ok(EvaluationTransition::Stopped(stop)) => {
            return CandidateRun::Stopped {
                terminal: Box::new(crate::proposal::ProposalTerminalFacts::Stopped {
                    progress: candidate_progress(problem, &facts, state, candidate_occurrence),
                    receipt: stop.receipt,
                    remaining: stop.remaining,
                }),
            };
        }
        Err(rejection) => {
            return CandidateRun::Accounting {
                terminal: Box::new(crate::proposal::ProposalTerminalFacts::AccountingRejected {
                    progress: candidate_progress(problem, &facts, state, candidate_occurrence),
                    rejection: AccountingRejectionFacts::from_rejection(
                        rejection.into_evidence(),
                        expected_root,
                    ),
                }),
            };
        }
    };
    let evaluated = EvaluatedCandidateFactsData::new(&facts, &state, &evaluation);
    let (validation_used, validation) = problem
        .validate_evaluated_candidate(current, &evaluated)
        .into_parts();
    assert_inventory(problem, baseline_inventory, "after candidate validation");
    match validation {
        Ok(()) => match validation_stage.complete(validation_used) {
            Ok(ValidationTransition::Completed(stop)) => CandidateRun::Accepted {
                facts,
                candidate_occurrence,
                state,
                evaluation,
                receipt: stop.receipt,
                remaining: stop.remaining,
            },
            Err(rejection) => CandidateRun::Accounting {
                terminal: Box::new(crate::proposal::ProposalTerminalFacts::AccountingRejected {
                    progress: candidate_progress(problem, &facts, state, candidate_occurrence),
                    rejection: AccountingRejectionFacts::from_rejection(
                        rejection.into_evidence(),
                        expected_root,
                    ),
                }),
            },
        },
        Err(error) => match validation_stage.fail(validation_used, error.clone()) {
            Ok(stop) => CandidateRun::Failed {
                facts,
                candidate_occurrence,
                evaluation,
                error,
                receipt: stop.receipt,
                remaining: stop.remaining,
            },
            Err(rejection) => CandidateRun::Accounting {
                terminal: Box::new(crate::proposal::ProposalTerminalFacts::AccountingRejected {
                    progress: candidate_progress(problem, &facts, state, candidate_occurrence),
                    rejection: AccountingRejectionFacts::from_rejection(
                        rejection.into_evidence(),
                        expected_root,
                    ),
                }),
            },
        },
    }
}

fn candidate_progress<P: Problem>(
    problem: &P,
    facts: &CandidateFacts<P>,
    state: P::State,
    occurrence: StateOccurrence<P::StateKey>,
) -> ProposalProgressFacts<P> {
    ProposalProgressFacts::materialized(problem, facts, state, occurrence.ordinal)
}

pub(super) fn attempted<P: Problem>(
    facts: &CandidateFacts<P>,
) -> crate::event::AttemptedCandidateEvidence<P> {
    let value = facts.attempted();
    crate::event::AttemptedCandidateEvidence {
        action_ordinal: value.action_ordinal(),
        action: value.action().clone(),
        candidate_ordinal: value.candidate_ordinal(),
        candidate: value.candidate().clone(),
    }
}
