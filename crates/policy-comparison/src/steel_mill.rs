// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Tier-D steel-mill slab-design fixture (`CSPLib` problem 38 style).
//!
//! Orders with a weight and color are assigned to slabs cut from a discrete
//! size catalog. Hard constraints: at most [`MAX_COLORS_PER_SLAB`] distinct
//! colors per slab and no slab loaded past the largest catalog size. The
//! objective is total cut waste (smallest catalog size covering the load,
//! minus the load). One entity slot per order holds its slab index.
//!
//! This is the SPARSE half of the tier-D structure ablation: constraints
//! couple only orders sharing a slab, so the constraint graph is a disjoint
//! union of small cliques that destroy/repair can settle locally. The dense
//! half is [`crate::machine_reassignment`], which shares the same
//! (violations, waste-cost) objective vocabulary.

use constraint_solver_core::{DeterministicRng, EvaluatedScore, ReproducibleRng as _, ScoreSchema};

use crate::archetype::OperatorArchetype;
use crate::harness::{ComparisonDomain, OperatorSpec};
use crate::scoring::{comparison_schema, comparison_score};

/// Discrete slab sizes available from the mill.
const SLAB_CATALOG: [i64; 4] = [12, 16, 21, 27];
/// Maximum distinct order colors one slab may carry.
const MAX_COLORS_PER_SLAB: usize = 2;
/// Distinct order colors in generated instances.
const COLOR_COUNT: u64 = 6;
/// Orders freed by the random destroy operator.
const RANDOM_ORDER_COUNT: usize = 3;

/// Generated steel-mill slab-design instance.
#[derive(Clone)]
pub struct SteelMillDomain {
    fixture: String,
    weights: Vec<i64>,
    colors: Vec<u64>,
    slab_count: usize,
    initial_slabs: Vec<i64>,
    schema: ScoreSchema,
}

/// Generates a seeded instance with `size` orders.
pub fn generate(instance_seed: u64, size: usize) -> SteelMillDomain {
    let mut rng = DeterministicRng::with_stream(instance_seed, "tier-d:steel-mill");
    let count = size.max(2);
    let slab_count = count.wrapping_shr(1).max(2);
    let mut weights = Vec::with_capacity(count);
    let mut colors = Vec::with_capacity(count);
    let mut initial_slabs = Vec::with_capacity(count);
    for _order in 0..count {
        let weight = rng.choose_u64_below(9).unwrap_or(0).saturating_add(1);
        weights.push(i64::try_from(weight).unwrap_or(1));
        colors.push(rng.choose_u64_below(COLOR_COUNT).unwrap_or(0));
        let slab = rng
            .choose_u64_below(u64::try_from(slab_count).unwrap_or(2))
            .unwrap_or(0);
        initial_slabs.push(i64::try_from(slab).unwrap_or(0));
    }
    SteelMillDomain {
        fixture: format!("tier-d:steel-mill:n{count}"),
        weights,
        colors,
        slab_count,
        initial_slabs,
        schema: comparison_schema("steel-mill"),
    }
}

/// Per-slab load, distinct colors, and member orders for one assignment.
struct SlabState {
    load: i64,
    colors: Vec<u64>,
    orders: Vec<usize>,
}

/// Largest catalog size (the hard per-slab load limit).
fn max_catalog() -> i64 {
    SLAB_CATALOG.last().copied().unwrap_or(0)
}

/// Waste for one slab load: smallest covering catalog size minus load.
fn slab_waste(load: i64) -> i64 {
    if load <= 0 || load > max_catalog() {
        return 0;
    }
    SLAB_CATALOG
        .iter()
        .filter(|size| **size >= load)
        .map(|size| size.saturating_sub(load))
        .min()
        .unwrap_or(0)
}

/// Hard-constraint violations for one slab: color excess plus overload.
fn slab_violations(state: &SlabState) -> i64 {
    let color_excess =
        i64::try_from(state.colors.len().saturating_sub(MAX_COLORS_PER_SLAB)).unwrap_or(0);
    let overload = state.load.saturating_sub(max_catalog()).max(0);
    color_excess.saturating_add(overload)
}

impl SteelMillDomain {
    fn slab_states(&self, values: &[i64]) -> Vec<SlabState> {
        let mut states: Vec<SlabState> = std::iter::repeat_with(|| SlabState {
            load: 0,
            colors: Vec::new(),
            orders: Vec::new(),
        })
        .take(self.slab_count)
        .collect();
        for (order, value) in values.iter().enumerate() {
            // Negative sentinels mark orders detached mid-repair.
            let Ok(slab_index) = usize::try_from(*value) else {
                continue;
            };
            let slab = slab_index.min(self.slab_count.saturating_sub(1));
            let (Some(state), Some(&weight), Some(&color)) = (
                states.get_mut(slab),
                self.weights.get(order),
                self.colors.get(order),
            ) else {
                continue;
            };
            state.load = state.load.saturating_add(weight);
            if !state.colors.contains(&color) {
                state.colors.push(color);
            }
            state.orders.push(order);
        }
        states
    }

    /// Assignment delta if `order` moved to `slab`: (violations, waste).
    fn placement_cost(&self, states: &[SlabState], order: usize, slab: usize) -> (i64, i64) {
        let (Some(state), Some(&weight), Some(&color)) = (
            states.get(slab),
            self.weights.get(order),
            self.colors.get(order),
        ) else {
            return (i64::MAX, i64::MAX);
        };
        let new_load = state.load.saturating_add(weight);
        let mut new_colors = state.colors.len();
        if !state.colors.contains(&color) {
            new_colors = new_colors.saturating_add(1);
        }
        let violations = i64::try_from(new_colors.saturating_sub(MAX_COLORS_PER_SLAB))
            .unwrap_or(0)
            .saturating_add(new_load.saturating_sub(max_catalog()).max(0));
        (violations, slab_waste(new_load))
    }
}

impl ComparisonDomain for SteelMillDomain {
    fn fixture_name(&self) -> &str {
        &self.fixture
    }

    fn entity_prefix(&self) -> &'static str {
        "order"
    }

    fn entity_count(&self) -> usize {
        self.weights.len()
    }

    fn initial_values(&self) -> Vec<i64> {
        self.initial_slabs.clone()
    }

    fn score(&self, values: &[i64]) -> EvaluatedScore {
        let states = self.slab_states(values);
        let violations = states.iter().fold(0_i64, |total, state| {
            total.saturating_add(slab_violations(state))
        });
        let waste = states.iter().fold(0_i64, |total, state| {
            total.saturating_add(slab_waste(state.load))
        });
        comparison_score(&self.schema, violations, waste)
    }

    fn operators(&self) -> Vec<OperatorSpec> {
        vec![
            OperatorSpec {
                id: "worst-waste-slab",
                static_weight: 2,
                archetype: OperatorArchetype::Targeted,
            },
            OperatorSpec {
                id: "violated-slab",
                static_weight: 3,
                archetype: OperatorArchetype::Related,
            },
            OperatorSpec {
                id: "random-orders",
                static_weight: 1,
                archetype: OperatorArchetype::Random,
            },
        ]
    }

    fn destroy(
        &self,
        operator_index: usize,
        values: &[i64],
        iteration: u64,
        seed: u64,
    ) -> Option<Vec<usize>> {
        let states = self.slab_states(values);
        // Ties break toward the lowest slab index, matching the other
        // domains' destroy-operator convention.
        match operator_index {
            0 => states
                .iter()
                .enumerate()
                .filter(|(_slab, state)| !state.orders.is_empty())
                .max_by_key(|(slab, state)| {
                    (
                        slab_waste(state.load),
                        state.load,
                        usize::MAX.saturating_sub(*slab),
                    )
                })
                .filter(|(_slab, state)| slab_waste(state.load) > 0)
                .map(|(_slab, state)| state.orders.clone()),
            1 => states
                .iter()
                .enumerate()
                .filter(|(_slab, state)| slab_violations(state) > 0)
                .max_by_key(|(slab, state)| {
                    (slab_violations(state), usize::MAX.saturating_sub(*slab))
                })
                .map(|(_slab, state)| state.orders.clone()),
            2 => {
                let mut rng = DeterministicRng::with_stream(
                    seed,
                    format!("{}:random-orders:{iteration}", self.fixture),
                );
                let mut freed = Vec::new();
                for _pick in 0..RANDOM_ORDER_COUNT.min(self.entity_count()) {
                    let Some(order) = rng.choose_index(self.entity_count()) else {
                        continue;
                    };
                    if !freed.contains(&order) {
                        freed.push(order);
                    }
                }
                (!freed.is_empty()).then_some(freed)
            }
            _other => None,
        }
    }

    fn repair(&self, free: &[usize], values: &mut [i64]) {
        // Heaviest-first greedy: each order takes the slab minimizing added
        // (violations, waste), ties toward the lowest slab index.
        let mut orders: Vec<usize> = free.to_vec();
        orders.sort_unstable();
        orders.dedup();
        orders
            .sort_by_key(|order| std::cmp::Reverse(self.weights.get(*order).copied().unwrap_or(0)));
        for order in orders {
            // Detach the order from its current slab before rescanning.
            if let Some(value) = values.get_mut(order) {
                *value = -1;
            }
            let states = self.slab_states(values);
            let best = (0..self.slab_count)
                .map(|slab| (self.placement_cost(&states, order, slab), slab))
                .min_by_key(|(cost, slab)| (*cost, *slab))
                .map_or(0, |(_cost, slab)| slab);
            if let Some(value) = values.get_mut(order) {
                *value = i64::try_from(best).unwrap_or(0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_is_deterministic() {
        let first = generate(21, 30);
        let second = generate(21, 30);
        assert_eq!(first.weights, second.weights);
        assert_eq!(first.colors, second.colors);
        assert_eq!(first.initial_slabs, second.initial_slabs);
    }

    #[test]
    fn repair_reduces_targeted_slab_violations() {
        let domain = generate(21, 30);
        let mut values = domain.initial_values();
        let before = domain.score(&values);
        let Some(free) = domain.destroy(1, &values, 0, 7) else {
            // No violated slab in this instance; waste operator must still fire.
            let free = domain.destroy(0, &values, 0, 7).expect("waste slab");
            domain.repair(&free, &mut values);
            return;
        };
        domain.repair(&free, &mut values);
        let after = domain.score(&values);
        assert!(
            after.score.values().first() <= before.score.values().first(),
            "repairing the most violated slab must not add violations"
        );
    }

    #[test]
    fn waste_covers_catalog_boundaries() {
        assert_eq!(slab_waste(12), 0);
        assert_eq!(slab_waste(13), 3);
        assert_eq!(slab_waste(27), 0);
        assert_eq!(slab_waste(28), 0, "overload is a violation, not waste");
        assert_eq!(slab_waste(0), 0, "empty slabs cost nothing");
    }
}
