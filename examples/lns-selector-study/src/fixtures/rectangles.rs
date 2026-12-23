// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Bounded-domain rectangles whose static hard-factor graph is sparse.
//!
//! Each generated cluster occupies its own horizontal lane. Within a lane,
//! variable `i` can occupy slots `i` or `i + 1`, so only consecutive
//! variables can ever be too close. Lanes are separated by the rectangle
//! height plus the required gap, making every cross-cluster interaction
//! impossible over the complete Cartesian product of candidate domains.

#![expect(
    clippy::expect_used,
    reason = "validated fixture construction bounds every coordinate and dense identifier; failures diagnose declaration operands"
)]

#[path = "rectangles_work.rs"]
mod rectangles_work;

use constraint_solver_lns::{
    CandidateFacts, CandidateValidationError, CandidateValidationErrorData, Conflict,
    ConflictEvaluation, ConflictSet, CountedWork, CountedWorkSpec, DeclaredAction,
    DestroyActionProblem, DestroySize, EvaluatedCandidateFacts, Evaluation as _, EvaluationContext,
    NoQuality, OrderedValues, PhaseExecution, PhaseFailure, PhaseFailureCode, Problem,
    RelatedVariables, ValidationUsed, VariableId,
};

use crate::manifest::{FixtureDeclaration, FixtureInputs, InitialAssignment};

/// A rectangle's top-left position on the integer plane.
pub type Position = (i32, i32);

/// A finite-domain rectangle fixture with a geometry-derived path per cluster.
#[derive(Clone, Debug)]
pub struct ClusteredRectangles {
    width: i32,
    height: i32,
    gap: i32,
    domains: Vec<Vec<Position>>,
    hard_pairs: Vec<(usize, usize)>,
    start: Vec<Position>,
    inventory: RectangleFixtureInventory,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
/// Error retained when a rectangle candidate disagrees with its submitted state.
pub enum RectangleFixtureValidationError {
    /// Candidate assignments do not form a valid domain state.
    #[error("the rectangle candidate is invalid")]
    InvalidCandidate,
}

/// Exact readable declaration of the finite rectangle fixture.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RectangleFixtureInventory {
    /// Shared rectangle width and height.
    pub rectangle_size: (i32, i32),
    /// Required gap between rectangles.
    pub gap: i32,
    /// Complete domain for every rectangle.
    pub domains: Vec<Vec<Position>>,
    /// Complete hard-factor edge list.
    pub hard_pairs: Vec<(usize, usize)>,
}

/// Readable assignments produced by min-conflicts repair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RectangleFixtureCandidate {
    /// Submitted variable/position pairs.
    pub assignments: Vec<(VariableId, Position)>,
}

impl ClusteredRectangles {
    /// The frozen two-cluster measurement fixture.
    #[must_use]
    pub fn study_fixture() -> Self {
        Self::two_clusters(4, 4, 2, 6, 6)
    }

    /// Builds two path-shaped clusters in disjoint candidate lanes.
    ///
    /// Each cluster must contain at least two rectangles. Dimensions and the
    /// required gap must be positive. These are fixture-declaration contracts,
    /// so invalid input is diagnosed immediately.
    ///
    /// # Panics
    ///
    /// Panics for a non-positive dimension or gap, a cluster smaller than two,
    /// or coordinates outside the supported `i32` range.
    #[must_use]
    pub fn two_clusters(
        width: i32,
        height: i32,
        gap: i32,
        first_cluster: usize,
        second_cluster: usize,
    ) -> Self {
        assert!(width > 0_i32, "rectangle width must be positive");
        assert!(height > 0_i32, "rectangle height must be positive");
        assert!(gap > 0_i32, "rectangle gap must be positive");
        assert!(
            first_cluster >= 2 && second_cluster >= 2,
            "each rectangle cluster must contain at least two variables"
        );
        let lane_offset = height
            .checked_add(gap)
            .expect("the second lane coordinate must fit i32");
        Self::from_lanes(
            width,
            height,
            gap,
            &[(first_cluster, 0), (second_cluster, lane_offset)],
        )
    }

    /// The anchored three-variable escape witness.
    ///
    /// Its domains are `{0}`, `{0, 6}`, and `{6, 12}` on the x axis for
    /// width four and gap two. The initial state `(0, 0, 6)` violates only
    /// `0-1`; the static hard graph remains the path `0-1-2`.
    #[must_use]
    pub fn anchored_three() -> Self {
        let domains: Vec<Vec<Position>> = vec![
            vec![(0_i32, 0_i32)],
            vec![(0_i32, 0_i32), (6_i32, 0_i32)],
            vec![(6_i32, 0_i32), (12_i32, 0_i32)],
        ];
        let hard_pairs = vec![(0, 1), (1, 2)];
        let inventory = RectangleFixtureInventory {
            rectangle_size: (4_i32, 4_i32),
            gap: 2,
            domains: domains.clone(),
            hard_pairs: hard_pairs.clone(),
        };
        Self {
            width: 4,
            height: 4,
            gap: 2,
            hard_pairs,
            start: vec![(0, 0), (0, 0), (6, 0)],
            domains,
            inventory,
        }
    }

    /// The shared rectangle dimensions as `(width, height)`.
    #[must_use]
    pub const fn rectangle_size(&self) -> (i32, i32) {
        (self.width, self.height)
    }

    /// The minimum required gap.
    #[must_use]
    pub const fn gap(&self) -> i32 {
        self.gap
    }

    /// Every variable's complete finite candidate domain.
    #[must_use]
    pub fn domains(&self) -> &[Vec<Position>] {
        &self.domains
    }

    /// The unordered binary hard-factor pairs, in declaration order.
    #[must_use]
    pub fn hard_pairs(&self) -> &[(usize, usize)] {
        &self.hard_pairs
    }

    /// A deterministic conflict-bearing assignment drawn from the domains.
    #[must_use]
    pub fn start(&self) -> Vec<Position> {
        self.start.clone()
    }

    /// Returns the direct structural inputs represented by this fixture.
    #[must_use]
    pub fn inputs(&self) -> FixtureInputs {
        FixtureInputs {
            declaration: FixtureDeclaration::ClusteredRectangles {
                rectangle_size: (self.width, self.height),
                gap: self.gap,
                domains: self.domains.clone(),
                hard_pairs: self.hard_pairs.clone(),
            },
            initial_assignment: InitialAssignment::RectanglePositions(self.start.clone()),
        }
    }

    fn from_lanes(width: i32, height: i32, gap: i32, lanes: &[(usize, i32)]) -> Self {
        let stride = width
            .checked_add(gap)
            .expect("candidate slot stride must fit i32");
        let total: usize = lanes.iter().map(|(length, _y)| *length).sum();
        let mut domains = Vec::with_capacity(total);
        let mut hard_pairs = Vec::with_capacity(total.saturating_sub(lanes.len()));
        let mut start = Vec::with_capacity(total);
        let mut first_slot = 0_usize;
        for &(length, y) in lanes {
            for local in 0..length {
                let local_i32 = i32::try_from(local)
                    .expect("cluster lengths must fit the coordinate vocabulary");
                let lower_x = local_i32
                    .checked_mul(stride)
                    .expect("candidate coordinates must fit i32");
                let upper_x = lower_x
                    .checked_add(stride)
                    .expect("candidate coordinates must fit i32");
                let domain = vec![(lower_x, y), (upper_x, y)];
                let initial = if local.rem_euclid(2) == 0 {
                    domain[1]
                } else {
                    domain[0]
                };
                domains.push(domain);
                start.push(initial);
                if local > 0 {
                    hard_pairs.push((first_slot + local - 1, first_slot + local));
                }
            }
            first_slot += length;
        }
        let inventory = RectangleFixtureInventory {
            rectangle_size: (width, height),
            gap,
            domains: domains.clone(),
            hard_pairs: hard_pairs.clone(),
        };
        Self {
            width,
            height,
            gap,
            domains,
            hard_pairs,
            start,
            inventory,
        }
    }

    fn too_close(&self, first: Position, second: Position) -> bool {
        let width = i64::from(self.width);
        let height = i64::from(self.height);
        let gap = i64::from(self.gap);
        let first_x = i64::from(first.0);
        let first_y = i64::from(first.1);
        let second_x = i64::from(second.0);
        let second_y = i64::from(second.1);
        first_x < second_x + width + gap
            && second_x < first_x + width + gap
            && first_y < second_y + height + gap
            && second_y < first_y + height + gap
    }

    /// Computes the fixture's conflict evaluation from its hard-factor graph.
    #[must_use]
    pub fn evaluate(&self, state: &[Position]) -> ConflictEvaluation<NoQuality> {
        assert_eq!(
            state.len(),
            self.domains.len(),
            "a clustered-rectangle state must assign every variable"
        );
        let conflicts = self
            .hard_pairs
            .iter()
            .filter(|(first, second)| self.too_close(state[*first], state[*second]))
            .map(|(first, second)| {
                Conflict::new([
                    VariableId(u32::try_from(*first).expect("fixture variables fit u32")),
                    VariableId(u32::try_from(*second).expect("fixture variables fit u32")),
                ])
            })
            .collect();
        let variable_count = u32::try_from(self.domains.len())
            .expect("fixture variables must fit the conflict vocabulary");
        ConflictEvaluation::new(ConflictSet::new(variable_count, conflicts), NoQuality)
    }
}

impl Problem for ClusteredRectangles {
    type State = Vec<Position>;
    type Quality = NoQuality;
    type Evaluation = ConflictEvaluation<NoQuality>;
    type Inventory = RectangleFixtureInventory;
    type StateKey = Vec<Position>;
    type Menu = Vec<DeclaredAction>;
    type ActionEvidence = DeclaredAction;
    type CandidateEvidence = RectangleFixtureCandidate;
    type RequestAtom = usize;
    type RealizedAtom = usize;
    type DecisionAtom = usize;
    type DecisionValue = Position;
    type RealizationValidationError = RectangleFixtureValidationError;
    type FinalValidationError = PhaseFailure;
    type Work = CountedWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        &self.inventory
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        state
    }

    fn legal_menu(&self, _state: &constraint_solver_lns::EvaluatedState<Self>) -> Self::Menu {
        (1..=self.domains.len())
            .filter_map(std::num::NonZeroUsize::new)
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
                u64::try_from(self.hard_pairs.len())
                    .expect("fixture pair count fits in work count"),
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
                RectangleFixtureValidationError::InvalidCandidate,
            ));
        }
        let mut reconstructed = current.state().clone();
        for (position, (variable, value)) in candidate.assignments.iter().enumerate() {
            if candidate.assignments[..position]
                .iter()
                .any(|(prior, _)| prior == variable)
            {
                return Err(CandidateValidationErrorData::Realization(
                    RectangleFixtureValidationError::InvalidCandidate,
                ));
            }
            let Some(slot) = variable.slot_within(reconstructed.len()) else {
                return Err(CandidateValidationErrorData::Realization(
                    RectangleFixtureValidationError::InvalidCandidate,
                ));
            };
            if !self.domains[slot].contains(value) {
                return Err(CandidateValidationErrorData::Realization(
                    RectangleFixtureValidationError::InvalidCandidate,
                ));
            }
            reconstructed[slot] = *value;
        }
        if reconstructed == *state {
            Ok(())
        } else {
            Err(CandidateValidationErrorData::Realization(
                RectangleFixtureValidationError::InvalidCandidate,
            ))
        }
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &constraint_solver_lns::EvaluatedState<Self>,
        candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), ValidationUsed<Self>, Self::FinalValidationError> {
        let valid = candidate.state().len() == self.domains.len()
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

impl DestroyActionProblem for ClusteredRectangles {
    fn destroy_size(&self, action: &Self::ActionEvidence) -> DestroySize {
        action.destroy
    }
}

impl RelatedVariables for ClusteredRectangles {
    fn related(&self, variable: VariableId, out: &mut Vec<(VariableId, u32)>) {
        let Some(slot) = variable.slot_within(self.domains.len()) else {
            return;
        };
        for &(first, second) in &self.hard_pairs {
            let neighbour = if first == slot {
                Some(second)
            } else if second == slot {
                Some(first)
            } else {
                None
            };
            if let Some(neighbour_slot) = neighbour {
                out.push((
                    VariableId(u32::try_from(neighbour_slot).expect("fixture variables fit u32")),
                    2,
                ));
            }
        }
    }
}
