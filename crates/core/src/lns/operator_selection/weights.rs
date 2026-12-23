// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Weight and probability helpers for operator selection.

use crate::ReproducibleRng;

use super::{
    model::{OperatorEligibility, OperatorSelectionRecord},
    policy::{OperatorSelectionPolicyKind, SegmentedRouletteConfig},
    policy_capability::OperatorSelectionPolicyCapability as _,
    segment::OperatorSegmentEvidence,
    slot::OperatorSelectionSlot,
};

pub(in crate::lns::operator_selection) fn choose_random_weighted<P>(
    policy: OperatorSelectionPolicyKind,
    config: SegmentedRouletteConfig,
    slots: &[OperatorSelectionSlot<P>],
    eligibility: &[OperatorEligibility],
    rng: &mut impl ReproducibleRng,
) -> Option<usize> {
    let weights = selection_weights(policy, config, slots, eligibility);
    let total_weight = weights
        .iter()
        .fold(0_u128, |total, weight| total.saturating_add(*weight));
    let total_tickets = usize::try_from(total_weight).ok()?;
    let mut ticket = u128::try_from(rng.choose_index(total_tickets)?).ok()?;
    for (index, weight) in weights.into_iter().enumerate() {
        if ticket < weight {
            return Some(index);
        }
        ticket = ticket.saturating_sub(weight);
    }
    None
}

pub(in crate::lns::operator_selection) fn probabilities_per_mille<P>(
    policy: OperatorSelectionPolicyKind,
    config: SegmentedRouletteConfig,
    slots: &[OperatorSelectionSlot<P>],
    eligibility: &[OperatorEligibility],
) -> Vec<u16> {
    let weights = selection_weights(policy, config, slots, eligibility);
    scaled_probabilities(&weights)
}

fn selection_weights<P>(
    policy: OperatorSelectionPolicyKind,
    config: SegmentedRouletteConfig,
    slots: &[OperatorSelectionSlot<P>],
    eligibility: &[OperatorEligibility],
) -> Vec<u128> {
    let weights = slots
        .iter()
        .enumerate()
        .map(|(index, slot)| {
            if eligibility[index].is_eligible() {
                match policy {
                    // Deterministic policies (round-robin, portfolio sweep,
                    // UCB) carry no ticket weights; eligible arms report the
                    // uniform placeholder and UCB scores live in the per-arm
                    // `ucb` evidence rows instead.
                    OperatorSelectionPolicyKind::UniformRandom
                    | OperatorSelectionPolicyKind::RoundRobin
                    | OperatorSelectionPolicyKind::PortfolioSweep
                    | OperatorSelectionPolicyKind::Ucb
                    | OperatorSelectionPolicyKind::DirichletTs => 1,
                    OperatorSelectionPolicyKind::StaticWeighted => u128::from(slot.static_weight()),
                    OperatorSelectionPolicyKind::SegmentedRoulette => {
                        u128::from(slot.current_weight())
                    }
                }
            } else {
                0
            }
        })
        .collect::<Vec<_>>();
    if policy.uses_segmented_weight_state() {
        segmented_floor_weights(&weights, config)
    } else {
        weights
    }
}

pub(in crate::lns::operator_selection) const fn selected_weight(
    policy: OperatorSelectionPolicyKind,
    selected: &OperatorSelectionRecord,
) -> u32 {
    match policy {
        OperatorSelectionPolicyKind::UniformRandom
        | OperatorSelectionPolicyKind::RoundRobin
        | OperatorSelectionPolicyKind::PortfolioSweep
        | OperatorSelectionPolicyKind::Ucb
        | OperatorSelectionPolicyKind::DirichletTs => 1,
        OperatorSelectionPolicyKind::StaticWeighted => selected.static_weight,
        OperatorSelectionPolicyKind::SegmentedRoulette => selected.current_weight,
    }
}

pub(in crate::lns::operator_selection) fn combined_reward(
    segment: OperatorSegmentEvidence,
    config: SegmentedRouletteConfig,
) -> i64 {
    let (quality_importance, reliability_importance) = config.bounded_importance();
    let scaled = i128::from(segment.quality_reward_sum)
        .saturating_mul(i128::from(quality_importance))
        .saturating_add(
            i128::from(segment.reliability_reward_sum)
                .saturating_mul(i128::from(reliability_importance)),
        )
        .checked_div(1_000)
        .unwrap_or(0);
    i64::try_from(scaled).unwrap_or_else(|_error| {
        if scaled.is_positive() {
            i64::MAX
        } else {
            i64::MIN
        }
    })
}

fn segmented_floor_weights(weights: &[u128], config: SegmentedRouletteConfig) -> Vec<u128> {
    let eligible_count = weights.iter().filter(|weight| **weight > 0).count();
    if eligible_count == 0 {
        return weights.to_vec();
    }
    let equal_share = 1_000_usize.checked_div(eligible_count).unwrap_or_default();
    let floor_per_mille = config
        .minimum_probability_per_mille
        .min(u16::try_from(equal_share).unwrap_or(u16::MAX));
    if floor_per_mille == 0 {
        return weights.to_vec();
    }
    let total_weight = weights
        .iter()
        .fold(0_u128, |total, weight| total.saturating_add(*weight));
    let reserved_probability = u128::from(floor_per_mille)
        .saturating_mul(u128::try_from(eligible_count).unwrap_or(u128::MAX));
    let remaining_probability = 1_000_u128.saturating_sub(reserved_probability);
    weights
        .iter()
        .map(|weight| {
            if *weight == 0 {
                0
            } else {
                u128::from(floor_per_mille)
                    .saturating_mul(total_weight)
                    .saturating_add(remaining_probability.saturating_mul(*weight))
            }
        })
        .collect()
}

fn scaled_probabilities(weights: &[u128]) -> Vec<u16> {
    let eligible_count = weights.iter().filter(|weight| **weight > 0).count();
    if eligible_count == 0 {
        return vec![0; weights.len()];
    }
    let total_weight = weights
        .iter()
        .fold(0_u128, |total, weight| total.saturating_add(*weight));
    let mut probabilities = weights
        .iter()
        .map(|weight| {
            if *weight == 0 {
                0
            } else {
                let scaled = (1_000_u128 * *weight)
                    .checked_div(total_weight)
                    .unwrap_or(0);
                u16::try_from(scaled).unwrap_or(u16::MAX)
            }
        })
        .collect::<Vec<_>>();
    distribute_probability_remainder(&mut probabilities, weights);
    probabilities
}

fn distribute_probability_remainder(probabilities: &mut [u16], weights: &[u128]) {
    let total = probabilities.iter().fold(0_u16, |total, probability| {
        total.saturating_add(*probability)
    });
    let mut remainder = 1_000_u16.saturating_sub(total);
    for (probability, weight) in probabilities.iter_mut().zip(weights) {
        if remainder == 0 {
            break;
        }
        if *weight == 0 {
            continue;
        }
        *probability = probability.saturating_add(1);
        remainder = remainder.saturating_sub(1);
    }
}
