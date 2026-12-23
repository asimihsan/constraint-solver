// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Structural search identity for rectangle arrangements.

use constraint_solver_lns::{
    CandidateFacts, CandidateValidationError, CandidateValidationErrorData, CountedWork,
    CountedWorkSpec, DestroyActionProblem, DestroySize, EvaluatedCandidateFacts, EvaluatedState,
    Evaluation as _, EvaluationContext, FeasibilityFirstScore, OrderedValues, PhaseExecution,
    PhaseFailure, PhaseFailureCode, Problem, ValidationUsed,
};

use crate::{Position, RectangleArrangement, RectangleQuality, Size};

/// Readable immutable arrangement declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RectangleInventory {
    /// Rectangle sizes in declaration order.
    pub sizes: Vec<Size>,
    /// Connection endpoints.
    pub connections: Vec<(usize, usize)>,
    /// Placement grid.
    pub grid: Size,
    /// Required gap.
    pub min_gap: u32,
    /// Target aspect ratio.
    pub target_aspect: (u16, u16),
}

/// One offered neighborhood size.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RectangleMoveAction {
    /// Maximum rectangles the candidate may change.
    destroy: DestroySize,
    /// Exact requested rectangle slots for this neighborhood.
    slots: OrderedValues<usize>,
}

impl RectangleMoveAction {
    /// Validates and retains the exact requested slots.
    pub fn try_new(
        destroy: DestroySize,
        slots: Vec<usize>,
    ) -> Result<Self, constraint_solver_lns::relation::OrderedValuesError<usize>> {
        Ok(Self {
            destroy,
            slots: OrderedValues::try_new(slots)?,
        })
    }

    /// Exact requested rectangle slots in semantic order.
    pub fn slots(&self) -> &[usize] {
        self.slots.as_slice()
    }

    /// Maximum rectangles the candidate may change.
    pub const fn destroy(&self) -> DestroySize {
        self.destroy
    }
}

/// Readable evidence for one generated move.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RectangleMoveCandidate {
    /// Changed rectangle slots and their submitted positions.
    pub assignments: Vec<(usize, Position)>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum RectangleValidationError {
    #[error("the generated rectangle candidate is invalid")]
    InvalidCandidate,
}

impl Problem for RectangleArrangement {
    /// `state[i]` is the top-left corner of rectangle `i`.
    type State = Vec<Position>;
    type Quality = RectangleQuality;
    type Evaluation = FeasibilityFirstScore<RectangleQuality>;
    type Inventory = RectangleInventory;
    type StateKey = Vec<Position>;
    type Menu = Vec<RectangleMoveAction>;
    type ActionEvidence = RectangleMoveAction;
    type CandidateEvidence = RectangleMoveCandidate;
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

    fn legal_menu(&self, _state: &EvaluatedState<Self>) -> Self::Menu {
        let mut slot_sets = vec![Vec::new()];
        for slot in 0..self.sizes.len() {
            let existing = slot_sets.len();
            for index in 0..existing {
                let mut with_slot = slot_sets[index].clone();
                with_slot.push(slot);
                slot_sets.push(with_slot);
            }
        }
        slot_sets
            .into_iter()
            .skip(1)
            .filter_map(|slots| {
                let destroy = DestroySize::new(std::num::NonZeroUsize::new(slots.len())?);
                RectangleMoveAction::try_new(destroy, slots).ok()
            })
            .collect()
    }

    fn requested_scope(&self, action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        action.slots.clone()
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
        current: &EvaluatedState<Self>,
        facts: &CandidateFacts<Self>,
        state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>> {
        let action = facts.attempted().action();
        let candidate = facts.attempted().candidate();
        if candidate.assignments.is_empty() || candidate.assignments.len() > action.destroy().get()
        {
            return Err(CandidateValidationErrorData::Realization(
                RectangleValidationError::InvalidCandidate,
            ));
        }
        let mut reconstructed = current.state().clone();
        for (position, (slot, value)) in candidate.assignments.iter().enumerate() {
            if candidate.assignments[..position]
                .iter()
                .any(|(prior, _)| prior == slot)
            {
                return Err(CandidateValidationErrorData::Realization(
                    RectangleValidationError::InvalidCandidate,
                ));
            }
            let (Some(size), Some(target)) = (self.sizes.get(*slot), reconstructed.get_mut(*slot))
            else {
                return Err(CandidateValidationErrorData::Realization(
                    RectangleValidationError::InvalidCandidate,
                ));
            };
            let in_bounds = value.x.saturating_add(size.width) <= self.grid.width
                && value.y.saturating_add(size.height) <= self.grid.height;
            if !in_bounds {
                return Err(CandidateValidationErrorData::Realization(
                    RectangleValidationError::InvalidCandidate,
                ));
            }
            *target = *value;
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
            && candidate.state().iter().enumerate().all(|(slot, value)| {
                self.sizes.get(slot).is_some_and(|size| {
                    value.x.saturating_add(size.width) <= self.grid.width
                        && value.y.saturating_add(size.height) <= self.grid.height
                })
            })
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

impl DestroyActionProblem for RectangleArrangement {
    fn destroy_size(&self, action: &Self::ActionEvidence) -> DestroySize {
        action.destroy()
    }
}
