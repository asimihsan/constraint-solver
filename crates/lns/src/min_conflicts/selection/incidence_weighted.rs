// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Conflict-incidence-weighted variable selection and its exact corners.

use std::num::NonZeroU64;

use deterministic_rng::{DeterministicRng, WeightedSampleExt as _, WeightedSamplingWorkspace};

use crate::conflict::{ConflictEvaluation, VariableId};
use crate::lns::DestroySize;
use crate::search::{EvaluatedState, Problem};
use crate::variable_selection::LegalVariables;

use super::{ConflictedK, RandomK, SelectFreed};

/// Samples variables without replacement with mass `conflict incidence + floor`.
///
/// `floor = 1` is the MAPF-LNS2 policy. A positive floor gives every variable,
/// including a currently unconflicted one, positive selection mass. The two
/// explicit corner constructors delegate to [`RandomK`] and [`ConflictedK`]
/// exactly; no finite floor is claimed to reproduce either corner.
///
/// The representation is private so additional policy state can be introduced
/// without exposing a closed runtime-policy enum.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IncidenceWeighted {
    mode: Mode,
}

/// Reusable weighted-sampling masses.
#[derive(Debug, Default)]
pub struct IncidenceWeightedWorkspace {
    weights: Vec<u128>,
    sampler: WeightedSamplingWorkspace,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Weighted { floor: NonZeroU64 },
    RandomKCorner,
    ConflictedKCorner,
}

impl IncidenceWeighted {
    /// Builds the weighted policy with the given positive mass floor.
    #[must_use]
    pub const fn with_floor(floor: NonZeroU64) -> Self {
        Self {
            mode: Mode::Weighted { floor },
        }
    }

    /// Builds the exact [`RandomK`] behavioural corner.
    #[must_use]
    pub const fn random_k_corner() -> Self {
        Self {
            mode: Mode::RandomKCorner,
        }
    }

    /// Builds the exact [`ConflictedK`] behavioural corner.
    #[must_use]
    pub const fn conflicted_k_corner() -> Self {
        Self {
            mode: Mode::ConflictedKCorner,
        }
    }
}

impl<P, V> SelectFreed<P> for IncidenceWeighted
where
    P: Problem<State = Vec<V>, Evaluation = ConflictEvaluation<<P as Problem>::Quality>>,
{
    type Workspace = IncidenceWeightedWorkspace;

    fn select(
        &self,
        problem: &P,
        current: &EvaluatedState<P>,
        legal: LegalVariables<'_>,
        destroy: DestroySize,
        rng: &mut DeterministicRng,
        workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        match self.mode {
            Mode::Weighted { floor } => {
                select_weighted::<P, V>(current, legal, destroy, floor, rng, workspace, selected);
            }
            Mode::RandomKCorner => {
                RandomK.select(problem, current, legal, destroy, rng, &mut (), selected);
            }
            Mode::ConflictedKCorner => {
                ConflictedK.select(problem, current, legal, destroy, rng, &mut (), selected);
            }
        }
    }
}

#[expect(
    clippy::expect_used,
    reason = "the state/conflict vocabulary equality and positive-floor arithmetic prove these conversions and the sampling request"
)]
#[expect(
    clippy::non_zero_suggestions,
    reason = "the sampler consumes plain u128 weights, so preserving a nonzero wrapper would add no type safety"
)]
#[expect(
    clippy::too_many_arguments,
    reason = "the private helper receives the immutable selection context plus reusable weights and output"
)]
fn select_weighted<P, V>(
    current: &EvaluatedState<P>,
    legal: LegalVariables<'_>,
    destroy: DestroySize,
    floor: NonZeroU64,
    rng: &mut DeterministicRng,
    workspace: &mut IncidenceWeightedWorkspace,
    selected: &mut Vec<VariableId>,
) where
    P: Problem<State = Vec<V>, Evaluation = ConflictEvaluation<<P as Problem>::Quality>>,
{
    let variable_count = current.state().len();
    let conflicts = current.evaluation().conflicts();
    assert_eq!(
        usize::try_from(conflicts.variable_count()).unwrap_or(usize::MAX),
        variable_count,
        "incidence-weighted selection requires the conflict vocabulary to match the state"
    );

    let floor_weight = u128::from(floor.get());
    workspace.weights.clear();
    workspace.weights.reserve(legal.len());
    for variable in legal {
        let incidence = conflicts.incidence(variable);
        workspace.weights.push(u128::from(incidence) + floor_weight);
    }

    let amount = destroy.get().min(legal.len());
    let sampled_slots = workspace
        .weights
        .sample_weighted_indices_without_replacement_with_workspace(
            amount,
            rng,
            &mut workspace.sampler,
        )
        .expect("positive weights and a clamped amount satisfy the sampler");
    for slot in sampled_slots {
        selected.push(legal.as_slice()[*slot]);
    }
}
