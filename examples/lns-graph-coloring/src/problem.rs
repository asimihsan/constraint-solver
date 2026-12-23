// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use std::num::NonZeroUsize;

use super::{
    Colour, GraphColouring, GraphColouringCandidate, GraphColouringInventory,
    GraphColouringValidationError,
};
use constraint_solver_lns::{
    CandidateFacts, CandidateValidationError, CandidateValidationErrorData, ConflictEvaluation,
    CountedWork, CountedWorkSpec, DeclaredAction, DestroySize, EvaluatedCandidateFacts,
    EvaluatedState, Evaluation as _, EvaluationContext, NoQuality, OrderedValues, PhaseExecution,
    PhaseFailure, PhaseFailureCode, Problem, ValidationUsed,
};
impl Problem for GraphColouring {
    type State = Vec<Colour>;
    type Quality = NoQuality;
    type Evaluation = ConflictEvaluation<NoQuality>;
    type Inventory = GraphColouringInventory;
    type StateKey = Vec<Colour>;
    type Menu = Vec<DeclaredAction>;
    type ActionEvidence = DeclaredAction;
    type CandidateEvidence = GraphColouringCandidate;
    type RequestAtom = usize;
    type RealizedAtom = usize;
    type DecisionAtom = usize;
    type DecisionValue = Colour;
    type RealizationValidationError = GraphColouringValidationError;
    type FinalValidationError = PhaseFailure;
    type Work = CountedWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        &self.inventory
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        state
    }

    fn legal_menu(&self, _state: &constraint_solver_lns::EvaluatedState<Self>) -> Self::Menu {
        (1..=self.graph.order())
            .filter_map(NonZeroUsize::new)
            .map(|amount| DeclaredAction {
                destroy: DestroySize::new(amount),
            })
            .collect()
    }

    fn requested_scope(&self, action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        OrderedValues::try_new(vec![action.destroy.get()])
            .expect("one requested destroy size is unique")
    }

    fn evaluate_with_work(
        &self,
        state: &Self::State,
        _context: EvaluationContext,
    ) -> (
        Self::Evaluation,
        constraint_solver_lns::EvaluationUsed<Self>,
    ) {
        (
            self.evaluate(state),
            CountedWork(
                u64::try_from(self.graph.edges().len()).expect("edge count fits in work count"),
            ),
        )
    }

    fn validate_candidate_submission(
        &self,
        current: &constraint_solver_lns::EvaluatedState<Self>,
        facts: &CandidateFacts<Self>,
        state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>> {
        let action = facts.attempted().action();
        let candidate = facts.attempted().candidate();
        if candidate.assignments.is_empty() || candidate.assignments.len() > action.destroy.get() {
            return Err(CandidateValidationErrorData::Realization(
                GraphColouringValidationError::InvalidCandidate,
            ));
        }
        let mut reconstructed = current.state().clone();
        for (position, (variable, colour)) in candidate.assignments.iter().enumerate() {
            if *colour >= self.colours
                || candidate.assignments[..position]
                    .iter()
                    .any(|(prior, _)| prior == variable)
            {
                return Err(CandidateValidationErrorData::Realization(
                    GraphColouringValidationError::InvalidCandidate,
                ));
            }
            let Some(slot) = variable.slot_within(reconstructed.len()) else {
                return Err(CandidateValidationErrorData::Realization(
                    GraphColouringValidationError::InvalidCandidate,
                ));
            };
            reconstructed[slot] = *colour;
        }
        if reconstructed == *state {
            Ok(())
        } else {
            Err(CandidateValidationErrorData::Realization(
                GraphColouringValidationError::InvalidCandidate,
            ))
        }
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &EvaluatedState<Self>,
        candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), ValidationUsed<Self>, Self::FinalValidationError> {
        let valid = candidate.state().len() == self.graph.order()
            && candidate
                .state()
                .iter()
                .all(|colour| *colour < self.colours)
            && candidate.evaluation().score() == self.evaluate(candidate.state()).score();
        if valid {
            PhaseExecution::completed((), CountedWork(1))
        } else {
            PhaseExecution::failed(
                CountedWork(1),
                PhaseFailure::new(PhaseFailureCode::OutputRejected, 0),
            )
        }
    }
}
