// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Owned candidate facts at the problem-validation boundary.

use crate::event::{ActionOrdinal, CandidateOrdinal};
use crate::relation::CandidateRelations;

use super::Problem;

/// Readable evidence for one engine-issued candidate attempt.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CandidateAttemptFactsData<Action, Candidate> {
    action_ordinal: ActionOrdinal,
    action: Action,
    candidate_ordinal: CandidateOrdinal,
    candidate: Candidate,
}

/// Attempt facts projected through a problem's readable evidence types.
pub type CandidateAttemptFacts<P> =
    CandidateAttemptFactsData<<P as Problem>::ActionEvidence, <P as Problem>::CandidateEvidence>;

impl<Action, Candidate> CandidateAttemptFactsData<Action, Candidate> {
    pub(crate) const fn new(
        action_ordinal: ActionOrdinal,
        action: Action,
        candidate_ordinal: CandidateOrdinal,
        candidate: Candidate,
    ) -> Self {
        Self {
            action_ordinal,
            action,
            candidate_ordinal,
            candidate,
        }
    }

    /// Position in the sealed legal menu.
    pub const fn action_ordinal(&self) -> ActionOrdinal {
        self.action_ordinal
    }

    /// Readable selected-action evidence.
    pub const fn action(&self) -> &Action {
        &self.action
    }

    /// Position in the selected action's generated sequence.
    pub const fn candidate_ordinal(&self) -> CandidateOrdinal {
        self.candidate_ordinal
    }

    /// Readable generated-candidate evidence.
    pub const fn candidate(&self) -> &Candidate {
        &self.candidate
    }
}

/// The single owner of attempted-candidate evidence and exact relations.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CandidateFactsData<Action, Candidate, Request, Realized, Decision, Value> {
    attempted: CandidateAttemptFactsData<Action, Candidate>,
    relations: CandidateRelations<Request, Realized, Decision, Value>,
}

/// Candidate facts projected through a problem's exact domain types.
pub type CandidateFacts<P> = CandidateFactsData<
    <P as Problem>::ActionEvidence,
    <P as Problem>::CandidateEvidence,
    <P as Problem>::RequestAtom,
    <P as Problem>::RealizedAtom,
    <P as Problem>::DecisionAtom,
    <P as Problem>::DecisionValue,
>;

impl<Action, Candidate, Request, Realized, Decision, Value>
    CandidateFactsData<Action, Candidate, Request, Realized, Decision, Value>
{
    pub(crate) const fn new(
        attempted: CandidateAttemptFactsData<Action, Candidate>,
        relations: CandidateRelations<Request, Realized, Decision, Value>,
    ) -> Self {
        Self {
            attempted,
            relations,
        }
    }

    /// Selected-action and generated-candidate evidence.
    pub const fn attempted(&self) -> &CandidateAttemptFactsData<Action, Candidate> {
        &self.attempted
    }

    /// Requested, realized, and changed facts with exact endpoint relations.
    pub const fn relations(&self) -> &CandidateRelations<Request, Realized, Decision, Value> {
        &self.relations
    }
}

/// A materialized candidate paired with its one authoritative evaluation.
pub struct EvaluatedCandidateFactsData<'candidate, Facts, State, Evaluation> {
    facts: &'candidate Facts,
    state: &'candidate State,
    evaluation: &'candidate Evaluation,
}

/// Evaluated candidate facts projected through a problem's exact types.
pub type EvaluatedCandidateFacts<'candidate, P> = EvaluatedCandidateFactsData<
    'candidate,
    CandidateFacts<P>,
    <P as Problem>::State,
    <P as Problem>::Evaluation,
>;

impl<'candidate, Facts, State, Evaluation>
    EvaluatedCandidateFactsData<'candidate, Facts, State, Evaluation>
{
    pub(crate) const fn new(
        facts: &'candidate Facts,
        state: &'candidate State,
        evaluation: &'candidate Evaluation,
    ) -> Self {
        Self {
            facts,
            state,
            evaluation,
        }
    }

    /// Candidate facts validated before evaluation.
    pub const fn facts(&self) -> &'candidate Facts {
        self.facts
    }

    /// Submitted materialized state.
    pub const fn state(&self) -> &'candidate State {
        self.state
    }

    /// Exact evaluation produced once for this state.
    pub const fn evaluation(&self) -> &'candidate Evaluation {
        self.evaluation
    }
}

/// Exact problem-owned reason a submitted candidate failed preflight.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CandidateValidationErrorData<Error> {
    /// Requested, realized, changed, or submitted-state agreement failed.
    Realization(Error),
}

impl<Error: std::fmt::Display> std::fmt::Display for CandidateValidationErrorData<Error> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Realization(error) => error.fmt(f),
        }
    }
}

impl<Error: std::error::Error + 'static> std::error::Error for CandidateValidationErrorData<Error> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Realization(error) => Some(error),
        }
    }
}

/// Candidate validation error projected through a problem's exact error type.
pub type CandidateValidationError<P> =
    CandidateValidationErrorData<<P as Problem>::RealizationValidationError>;
