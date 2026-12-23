// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The LNS v2 problem and proposal boundaries.

use constraint_solver_model::FeasibilityFirstScore;

mod facts;
mod phase;

pub use facts::{
    CandidateAttemptFacts, CandidateAttemptFactsData, CandidateFacts, CandidateFactsData,
    CandidateValidationError, CandidateValidationErrorData, EvaluatedCandidateFacts,
    EvaluatedCandidateFactsData,
};
pub use phase::{
    BackendUsed, EvaluationContext, EvaluationUsed, MaterializationUsed, PhaseExecution,
    ProblemWorkSpec, RealizationUsed, RepairConstructionUsed, SelectionUsed, ValidationUsed,
};

use crate::relation::OrderedValues;
use crate::work::{PhaseSpec, ValidationSlot, WorkSpec};

/// What one evaluation of a state produces.
pub trait Evaluation: Clone + Eq {
    /// Quality compared only among equally feasible states.
    type Quality: Copy + Ord;

    /// The feasibility-first score carried by this evaluation.
    fn score(&self) -> FeasibilityFirstScore<Self::Quality>;
}

impl<Q: Copy + Ord> Evaluation for FeasibilityFirstScore<Q> {
    type Quality = Q;

    fn score(&self) -> Self {
        *self
    }
}

/// A readable, sealed legal-action menu.
///
/// The order returned by [`LegalMenu::action`] is authoritative. The engine
/// enumerates it and is the sole [`crate::ActionOrdinal`] mint.
pub trait LegalMenu {
    /// Readable evidence naming one offered action.
    type ActionEvidence: Clone + Eq;

    /// Number of actions in the sealed menu.
    fn len(&self) -> usize;

    /// Returns the action at `index` in authoritative order.
    fn action(&self, index: usize) -> Option<&Self::ActionEvidence>;

    /// Whether the menu is empty.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl<T: Clone + Eq> LegalMenu for Vec<T> {
    type ActionEvidence = T;

    fn len(&self) -> usize {
        self.as_slice().len()
    }

    fn action(&self, index: usize) -> Option<&Self::ActionEvidence> {
        self.get(index)
    }
}

/// A search problem with readable inventory and exact structural state keys.
pub trait Problem {
    /// One immutable, complete solution state.
    type State: Clone;
    /// Quality compared only among equally feasible states.
    type Quality: Copy + Ord;
    /// Evaluation computed once and carried with a state.
    type Evaluation: Evaluation<Quality = Self::Quality>;
    /// Readable offered entity/action/domain data.
    type Inventory: Clone + Eq;
    /// Exact future-relevant structural state key.
    type StateKey: Clone + Eq;
    /// Owned legal menu retained by the engine for one transaction.
    type Menu: LegalMenu<ActionEvidence = Self::ActionEvidence>;
    /// Readable evidence naming an action from the legal menu.
    type ActionEvidence: Clone + Eq;
    /// Readable evidence describing a generated candidate.
    type CandidateEvidence: Clone + Eq;
    /// One atom in the problem-derived requested scope.
    type RequestAtom: Clone + Eq;
    /// One atom in the dependency-closed realized scope.
    type RealizedAtom: Clone + Eq;
    /// One decision whose value may change.
    type DecisionAtom: Clone + Eq;
    /// Exact readable value of a decision.
    type DecisionValue: Clone + Eq;
    /// Exact typed error returned by pre-evaluation candidate validation.
    type RealizationValidationError: Clone + Eq;
    /// Exact typed error returned after authoritative evaluation.
    type FinalValidationError: Clone + Eq;
    /// Seven-phase work vocabulary, linked to final validation failure.
    type Work: WorkSpec<Validation: PhaseSpec<ValidationSlot, Failure = Self::FinalValidationError>>;

    /// The run's readable inventory.
    fn inventory(&self) -> &Self::Inventory;
    /// Returns the exact structural key for `state`.
    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey;
    /// Builds the exact legal menu for the evaluated current state.
    fn legal_menu(&self, state: &EvaluatedState<Self>) -> Self::Menu
    where
        Self: Sized;
    /// Derives the requested scope exactly once from the selected action.
    fn requested_scope(&self, action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom>;
    /// Evaluates a state with an explicit setup or transaction context.
    fn evaluate_with_work(
        &self,
        state: &Self::State,
        context: EvaluationContext,
    ) -> (Self::Evaluation, EvaluationUsed<Self>)
    where
        Self: Sized;
    /// Validates agreement among selected, realized, changed, and submitted facts.
    fn validate_candidate_submission(
        &self,
        current: &EvaluatedState<Self>,
        facts: &CandidateFacts<Self>,
        state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>>
    where
        Self: Sized;
    /// Validates the exact candidate evaluation before acceptance.
    fn validate_evaluated_candidate(
        &self,
        current: &EvaluatedState<Self>,
        candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), ValidationUsed<Self>, Self::FinalValidationError>
    where
        Self: Sized;
}

/// The score type of a problem.
pub type Score<P> = FeasibilityFirstScore<<P as Problem>::Quality>;

/// A problem's state paired with its evaluation.
pub type EvaluatedState<P> = Evaluated<<P as Problem>::State, <P as Problem>::Evaluation>;

/// The quality of a problem with no soft objective.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct NoQuality;

/// A state paired with the evaluation computed for it.
#[derive(Clone, Debug)]
pub struct Evaluated<State, E> {
    state: State,
    evaluation: E,
}

impl<State, E> Evaluated<State, E> {
    pub(crate) const fn from_parts(state: State, evaluation: E) -> Self {
        Self { state, evaluation }
    }

    /// Returns the state.
    pub const fn state(&self) -> &State {
        &self.state
    }

    /// Consumes the pair, returning the state.
    pub fn into_state(self) -> State {
        self.state
    }

    /// Returns the carried evaluation.
    pub const fn evaluation(&self) -> &E {
        &self.evaluation
    }
}

/// Initial evaluated state plus separately retained setup work.
pub struct RunSetupEvaluation<P: Problem> {
    evaluated: EvaluatedState<P>,
    used: EvaluationUsed<P>,
}

impl<P: Problem> RunSetupEvaluation<P> {
    /// Evaluates the initial state in the explicit run-setup context.
    pub fn evaluate(problem: &P, state: P::State) -> Self {
        let (evaluation, used) = problem.evaluate_with_work(&state, EvaluationContext::RunSetup);
        Self {
            evaluated: Evaluated::from_parts(state, evaluation),
            used,
        }
    }

    /// Borrows the initial evaluated state.
    pub const fn evaluated(&self) -> &EvaluatedState<P> {
        &self.evaluated
    }

    /// Borrows setup evaluation work, which is never transaction work.
    pub const fn used(&self) -> &EvaluationUsed<P> {
        &self.used
    }

    /// Separates the evaluated state from setup work.
    pub fn into_parts(self) -> (EvaluatedState<P>, EvaluationUsed<P>) {
        (self.evaluated, self.used)
    }
}

impl<State, E: Evaluation> Evaluated<State, E> {
    /// Returns the carried score.
    pub fn score(&self) -> FeasibilityFirstScore<E::Quality> {
        self.evaluation.score()
    }
}

/// A data-only proposal producer.
pub trait Propose<P: Problem> {
    /// Read-only adaptive-policy view supplied by the engine.
    type PolicyView: ?Sized;

    /// Produces one complete transaction decision from the sealed menu.
    fn propose<'menu>(
        &mut self,
        context: crate::proposal::ProposalContext<'_, P, Self::PolicyView>,
        menu: crate::proposal::ProposalMenu<'menu, P>,
    ) -> crate::proposal::ProposalData<'menu, P>;
}
