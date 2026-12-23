// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::{
    AspectDistance, Position, RectangleCandidate, RectangleInventory, RectangleLayout,
    RectangleValidationError,
};
use constraint_solver_lns::{
    CandidateFacts, CandidateValidationError, CandidateValidationErrorData, ConflictEvaluation,
    CountedWork, CountedWorkSpec, DeclaredAction, DestroySize, EvaluatedCandidateFacts,
    EvaluatedState, Evaluation as _, EvaluationContext, OrderedValues, PhaseExecution,
    PhaseFailure, PhaseFailureCode, Problem, ValidationUsed,
};

impl Problem for RectangleLayout {
    type State = Vec<Position>;
    type Quality = AspectDistance;
    type Evaluation = ConflictEvaluation<AspectDistance>;
    type Inventory = RectangleInventory;
    type StateKey = Vec<Position>;
    type Menu = Vec<DeclaredAction>;
    type ActionEvidence = DeclaredAction;
    type CandidateEvidence = RectangleCandidate;
    type RequestAtom = usize;
    type RealizedAtom = usize;
    type DecisionAtom = usize;
    type DecisionValue = Position;
    type RealizationValidationError = RectangleValidationError;
    type FinalValidationError = PhaseFailure;
    type Work = CountedWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        &self.inventory
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        state
    }

    fn legal_menu(&self, _state: &constraint_solver_lns::EvaluatedState<Self>) -> Self::Menu {
        (1..=self.sizes.len())
            .filter_map(std::num::NonZeroUsize::new)
            .map(|amount| DeclaredAction {
                destroy: DestroySize::new(amount),
            })
            .collect()
    }

    fn requested_scope(&self, action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        OrderedValues::singleton(action.destroy.get())
    }

    fn evaluate_with_work(
        &self,
        state: &Self::State,
        _context: EvaluationContext,
    ) -> (
        Self::Evaluation,
        constraint_solver_lns::EvaluationUsed<Self>,
    ) {
        let pairs = (1..state.len()).sum::<usize>();
        (
            self.evaluate(state),
            CountedWork(u64::try_from(pairs).unwrap_or(u64::MAX)),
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
                RectangleValidationError::InvalidCandidate,
            ));
        }
        let mut reconstructed = current.state().clone();
        for (position, (variable, value)) in candidate.assignments.iter().enumerate() {
            if candidate.assignments[..position]
                .iter()
                .any(|(prior, _)| prior == variable)
            {
                return Err(CandidateValidationErrorData::Realization(
                    RectangleValidationError::InvalidCandidate,
                ));
            }
            let Some(slot) = variable.slot_within(reconstructed.len()) else {
                return Err(CandidateValidationErrorData::Realization(
                    RectangleValidationError::InvalidCandidate,
                ));
            };
            reconstructed[slot] = *value;
        }
        if reconstructed == *state {
            Ok(())
        } else {
            Err(CandidateValidationErrorData::Realization(
                RectangleValidationError::InvalidCandidate,
            ))
        }
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &EvaluatedState<Self>,
        candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), ValidationUsed<Self>, Self::FinalValidationError> {
        let valid = candidate.state().len() == self.sizes.len()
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
