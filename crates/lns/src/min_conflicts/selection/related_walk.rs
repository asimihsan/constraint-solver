// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Arity-discounted structural/uniform selection over static relationships.

use deterministic_rng::{
    DeterministicRng, ReproducibleRng as _, WeightedSampleExt as _, WeightedSamplingWorkspace,
};

use crate::conflict::VariableId;
use crate::lns::DestroySize;
use crate::related::RelatedVariables;
use crate::search::EvaluatedState;
use crate::variable_selection::LegalVariables;

use super::SelectFreed;

/// Mixes uniform exploration with a walk over declared static relationships.
///
/// The seed is uniform over all variables. Each later selection makes one
/// exact 50/50 branch draw: false selects uniformly from the remaining
/// variables, while true selects from relationships of the most recently
/// chosen variable. Empty structural support falls back to the same uniform
/// draw after the branch draw.
///
/// Structural mass for a candidate is the sum of `1 / full_constraint_arity`
/// over its eligible relationship occurrences. Occurrences are not deduplicated.
/// The distribution uses an exact hybrid rejection sampler: it retains uniform
/// occurrence proposals when they have the better acceptance probability and
/// otherwise uses power-of-two proposal weights. No floats, fixed-point
/// approximation, least-common-multiple scaling, or biased retry cap are used.
///
/// This is inspired by iVRG's structural term, but it is not iVRG: the kernel
/// has neither iVRG's selection-frequency index nor its tournament.
///
/// Before consuming RNG, selection caches and validates every source stream in
/// ascending variable order. For `V` variables and `T` relationship
/// occurrences, that preflight takes `O(V + T)` time and `O(V + T)` space.
/// The dyadic envelope accepts with probability greater than one half; choosing
/// the better of it and the uniform-occurrence envelope therefore takes fewer
/// than two expected outer attempts and never worsens the original procedure.
/// Its worst-case runtime remains unbounded; deliberately, there is no retry
/// cap that could bias the result.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RelatedWalk;

/// Reusable relationship-walk buffers.
#[derive(Debug, Default)]
pub struct RelatedWalkWorkspace {
    relationships: Vec<Vec<(VariableId, u32)>>,
    selected_slots: Vec<bool>,
    eligible: Vec<(VariableId, u32)>,
    proposal_weights: Vec<u128>,
    sampler: WeightedSamplingWorkspace,
}

impl<P, V> SelectFreed<P> for RelatedWalk
where
    P: RelatedVariables<State = Vec<V>>,
{
    type Workspace = RelatedWalkWorkspace;

    #[expect(
        clippy::expect_used,
        reason = "the shared variable-selection validator proves legal ids fit the current state"
    )]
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
        let variable_count = current.state().len();
        preflight_relationships(problem, variable_count, &mut workspace.relationships);
        let amount = destroy.get().min(legal.len());
        if amount == 0 {
            return;
        }

        let Some(seed_index) = rng.choose_index(legal.len()) else {
            return;
        };
        let seed_slot = legal.as_slice()[seed_index]
            .slot_within(variable_count)
            .expect("validated legal selection domain contains state slots");
        workspace.selected_slots.clear();
        workspace.selected_slots.resize(variable_count, false);
        workspace.selected_slots[seed_slot] = true;
        selected.push(variable_id(seed_slot));

        let mut selected_count = 1_usize;
        let mut source_slot = seed_slot;
        while selected_count < amount {
            let structural = rng.next_bool();
            let chosen_slot = if structural {
                workspace.eligible.clear();
                workspace.eligible.extend(
                    workspace.relationships[source_slot].iter().copied().filter(
                        |(candidate, _arity)| {
                            candidate.slot_within(variable_count).is_some_and(|slot| {
                                !workspace.selected_slots[slot] && legal.contains(candidate)
                            })
                        },
                    ),
                );
                if workspace.eligible.is_empty() {
                    choose_uniform_remaining(&workspace.selected_slots, legal, selected_count, rng)
                } else {
                    choose_structural(
                        &workspace.eligible,
                        &mut workspace.proposal_weights,
                        &mut workspace.sampler,
                        variable_count,
                        rng,
                    )
                }
            } else {
                choose_uniform_remaining(&workspace.selected_slots, legal, selected_count, rng)
            };
            workspace.selected_slots[chosen_slot] = true;
            selected.push(variable_id(chosen_slot));
            source_slot = chosen_slot;
            selected_count = selected_count.saturating_add(1);
        }
    }
}

#[expect(
    clippy::expect_used,
    reason = "the current state supplies an addressable VariableId vocabulary"
)]
fn variable_id(slot: usize) -> VariableId {
    VariableId(u32::try_from(slot).expect("a state slot fits VariableId"))
}

fn preflight_relationships<P>(
    problem: &P,
    variable_count: usize,
    relationships: &mut Vec<Vec<(VariableId, u32)>>,
) where
    P: RelatedVariables,
{
    if relationships.len() < variable_count {
        relationships.resize_with(variable_count, Vec::new);
    }
    for (source_slot, appended) in relationships.iter_mut().enumerate().take(variable_count) {
        let source = variable_id(source_slot);
        appended.clear();
        problem.related(source, appended);
        for (occurrence, (candidate, arity)) in appended.iter().enumerate() {
            assert!(
                *arity >= 2,
                "related-walk provider emitted invalid full arity {} at occurrence {} from source {} to candidate {}; expected at least 2",
                arity,
                occurrence,
                source.0,
                candidate.0
            );
        }
    }
}

#[expect(
    clippy::expect_used,
    reason = "the caller enters this helper only while a remaining variable exists"
)]
fn choose_uniform_remaining(
    selected: &[bool],
    legal: LegalVariables<'_>,
    selected_count: usize,
    rng: &mut DeterministicRng,
) -> usize {
    let remaining_count = legal.len().saturating_sub(selected_count);
    let remaining_rank = rng
        .choose_index(remaining_count)
        .expect("a clamped destroy request leaves a remaining variable");
    legal
        .iter()
        .filter_map(|variable| variable.slot_within(selected.len()))
        .filter(|slot| !selected[*slot])
        .nth(remaining_rank)
        .expect("the selected count matches the selected bitmap")
}

#[expect(
    clippy::expect_used,
    reason = "validated nonempty eligible support proves all sampling bounds"
)]
fn choose_structural(
    eligible: &[(VariableId, u32)],
    proposal_weights: &mut Vec<u128>,
    sampler: &mut WeightedSamplingWorkspace,
    variable_count: usize,
    rng: &mut DeterministicRng,
) -> usize {
    let (minimum_arity, maximum_floor) = eligible.iter().fold(
        (u32::MAX, 0_u32),
        |(minimum, maximum), (_candidate, arity)| {
            (minimum.min(*arity), maximum.max(dyadic_floor(*arity)))
        },
    );
    proposal_weights.clear();
    let proposal_total = eligible
        .iter()
        .try_fold(0_u128, |total, (_candidate, arity)| {
            let weight = dyadic_proposal_weight(maximum_floor, dyadic_floor(*arity));
            proposal_weights.push(weight);
            total.checked_add(weight)
        })
        .expect("supported 32/64-bit vocabularies fit the dyadic proposal total");
    let occurrence_count = u128::try_from(eligible.len()).expect("eligible length fits u128");
    let uniform_cost = occurrence_count
        .checked_mul(u128::from(maximum_floor))
        .expect("supported vocabularies fit the uniform-envelope comparison");
    let dyadic_cost = u128::from(minimum_arity)
        .checked_mul(proposal_total)
        .expect("supported vocabularies fit the dyadic-envelope comparison");
    let uniform_is_better = uniform_cost <= dyadic_cost;
    if uniform_is_better {
        return choose_minimum_envelope(eligible, minimum_arity, variable_count, rng);
    }
    choose_dyadic_envelope(eligible, proposal_weights, sampler, variable_count, rng)
}

const fn dyadic_floor(arity: u32) -> u32 {
    1_u32 << arity.ilog2()
}

const fn dyadic_proposal_weight(maximum_floor: u32, occurrence_floor: u32) -> u128 {
    1_u128 << (maximum_floor.trailing_zeros() - occurrence_floor.trailing_zeros())
}

#[expect(
    clippy::expect_used,
    reason = "validated nonempty eligible support proves all sampling bounds"
)]
fn choose_minimum_envelope(
    eligible: &[(VariableId, u32)],
    minimum_arity: u32,
    variable_count: usize,
    rng: &mut DeterministicRng,
) -> usize {
    loop {
        let occurrence_index = rng
            .choose_index(eligible.len())
            .expect("eligible structural support is nonempty");
        let (candidate, arity) = eligible[occurrence_index];
        let ticket = rng
            .choose_u64_below(u64::from(arity))
            .expect("validated full arity is nonzero");
        if ticket < u64::from(minimum_arity) {
            return candidate
                .slot_within(variable_count)
                .expect("eligible candidates are in range");
        }
    }
}

#[expect(
    clippy::expect_used,
    reason = "positive checked dyadic weights and validated arities prove sampling succeeds"
)]
fn choose_dyadic_envelope(
    eligible: &[(VariableId, u32)],
    proposal_weights: &[u128],
    sampler: &mut WeightedSamplingWorkspace,
    variable_count: usize,
    rng: &mut DeterministicRng,
) -> usize {
    loop {
        let occurrence_index = proposal_weights
            .sample_weighted_indices_without_replacement_with_workspace(1, rng, sampler)
            .expect("positive dyadic proposal weights are representable")[0];
        let (candidate, arity) = eligible[occurrence_index];
        let ticket = rng
            .choose_u64_below(u64::from(arity))
            .expect("validated full arity is nonzero");
        if ticket < u64::from(dyadic_floor(arity)) {
            return candidate
                .slot_within(variable_count)
                .expect("eligible candidates are in range");
        }
    }
}
