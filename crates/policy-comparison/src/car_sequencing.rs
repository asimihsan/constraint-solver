// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Tier-A car-sequencing fixture with option-capacity constraints.
//!
//! Cars carry option bitmasks; every option `o` allows at most `p_o` cars in
//! any `q_o` consecutive sequence slots. Entity slots hold random-key values;
//! the sequence orders cars by ascending `(key, index)`. The score minimizes
//! total capacity excess first and summed squared window excess second.

use constraint_solver_core::{DeterministicRng, EvaluatedScore, ReproducibleRng as _, ScoreSchema};

use crate::archetype::OperatorArchetype;
use crate::harness::{ComparisonDomain, OperatorSpec};
use crate::keyspace::{KEY_GAP, has_viable_gap, insertion_key};
use crate::scoring::{comparison_schema, comparison_score};

/// Option capacities as `(p, q)`: at most `p` cars per `q` consecutive slots.
const OPTION_CAPACITIES: [(u32, usize); 5] = [(1, 2), (2, 3), (1, 3), (2, 5), (1, 5)];
const CLASS_COUNT: usize = 6;
const DESTROY_WINDOW: usize = 8;

/// Generated car-sequencing instance.
#[derive(Clone)]
pub struct CarSequencingDomain {
    fixture: String,
    car_options: Vec<u32>,
    initial_keys: Vec<i64>,
    schema: ScoreSchema,
}

/// Generates a seeded instance with `size` cars.
pub fn generate(instance_seed: u64, size: usize) -> CarSequencingDomain {
    let mut rng = DeterministicRng::with_stream(instance_seed, "tier-a:car-sequencing");
    let count = size.max(OPTION_CAPACITIES.len().saturating_mul(2));
    let mut class_masks = Vec::with_capacity(CLASS_COUNT);
    for _class in 0..CLASS_COUNT {
        let mut mask = 0_u32;
        for option in 0..OPTION_CAPACITIES.len() {
            // Each option is demanded by roughly a third of classes, keeping
            // instances tight but not hopeless so search has dynamic range.
            if rng.choose_u64_below(3).unwrap_or(0) < 1 {
                mask |= 1_u32.wrapping_shl(u32::try_from(option).unwrap_or(0));
            }
        }
        class_masks.push(mask);
    }
    let mut car_options = Vec::with_capacity(count);
    for _car in 0..count {
        let class = rng.choose_index(CLASS_COUNT).unwrap_or(0);
        car_options.push(class_masks.get(class).copied().unwrap_or(0));
    }
    let mut initial_keys = vec![0_i64; count];
    for (rank, key) in initial_keys.iter_mut().enumerate() {
        *key = i64::try_from(rank.saturating_add(1))
            .unwrap_or(i64::MAX)
            .saturating_mul(KEY_GAP);
    }
    CarSequencingDomain {
        fixture: format!("tier-a:car-sequencing:n{count}"),
        car_options,
        initial_keys,
        schema: comparison_schema("car-sequencing"),
    }
}

impl CarSequencingDomain {
    const fn car_count(&self) -> usize {
        self.car_options.len()
    }

    fn sequence(&self, values: &[i64]) -> Vec<usize> {
        let mut sequence: Vec<usize> = (0..self.car_count()).collect();
        sequence.sort_by_key(|car| (values.get(*car).copied().unwrap_or(i64::MAX), *car));
        sequence
    }

    fn has_option(&self, car: usize, option: usize) -> bool {
        let mask = self.car_options.get(car).copied().unwrap_or(0);
        mask & 1_u32.wrapping_shl(u32::try_from(option).unwrap_or(0)) != 0
    }

    /// Total excess and squared excess over all option windows of `sequence`.
    fn window_excess(&self, sequence: &[usize]) -> (i64, i64) {
        let mut total = 0_i64;
        let mut squared = 0_i64;
        for (option, (capacity, window)) in OPTION_CAPACITIES.iter().enumerate() {
            if sequence.len() < *window {
                continue;
            }
            for slice in sequence.windows(*window) {
                let used = slice
                    .iter()
                    .filter(|car| self.has_option(**car, option))
                    .count();
                let excess = i64::try_from(used).unwrap_or(i64::MAX) - i64::from(*capacity);
                if excess > 0 {
                    total = total.saturating_add(excess);
                    squared = squared.saturating_add(excess.saturating_mul(excess));
                }
            }
        }
        (total, squared)
    }

    /// Excess contribution of the window of `q_max` slots starting at `start`.
    fn window_score_at(&self, sequence: &[usize], start: usize) -> i64 {
        let mut total = 0_i64;
        for (option, (capacity, window)) in OPTION_CAPACITIES.iter().enumerate() {
            let Some(slice) = sequence.get(start..start.saturating_add(*window)) else {
                continue;
            };
            let used = slice
                .iter()
                .filter(|car| self.has_option(**car, option))
                .count();
            let excess = i64::try_from(used).unwrap_or(i64::MAX) - i64::from(*capacity);
            if excess > 0 {
                total = total.saturating_add(excess);
            }
        }
        total
    }

    /// Per-option total excess, used to pick the most violated option.
    fn option_excess(&self, sequence: &[usize]) -> Vec<i64> {
        let mut totals = vec![0_i64; OPTION_CAPACITIES.len()];
        for (option, (capacity, window)) in OPTION_CAPACITIES.iter().enumerate() {
            if sequence.len() < *window {
                continue;
            }
            for slice in sequence.windows(*window) {
                let used = slice
                    .iter()
                    .filter(|car| self.has_option(**car, option))
                    .count();
                let excess = i64::try_from(used).unwrap_or(i64::MAX) - i64::from(*capacity);
                if excess > 0
                    && let Some(total) = totals.get_mut(option)
                {
                    *total = total.saturating_add(excess);
                }
            }
        }
        totals
    }

    fn option_count(&self, car: usize) -> u32 {
        self.car_options.get(car).copied().unwrap_or(0).count_ones()
    }
}

impl ComparisonDomain for CarSequencingDomain {
    fn fixture_name(&self) -> &str {
        &self.fixture
    }

    fn entity_prefix(&self) -> &'static str {
        "car-key"
    }

    fn entity_count(&self) -> usize {
        self.car_count()
    }

    fn initial_values(&self) -> Vec<i64> {
        self.initial_keys.clone()
    }

    fn score(&self, values: &[i64]) -> EvaluatedScore {
        let (total, squared) = self.window_excess(&self.sequence(values));
        comparison_score(&self.schema, total, squared)
    }

    fn operators(&self) -> Vec<OperatorSpec> {
        vec![
            OperatorSpec {
                id: "worst-window",
                static_weight: 3,
                archetype: OperatorArchetype::Targeted,
            },
            OperatorSpec {
                id: "violating-option",
                static_weight: 2,
                archetype: OperatorArchetype::Related,
            },
            OperatorSpec {
                id: "random-cars",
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
        let sequence = self.sequence(values);
        let count = sequence.len();
        match operator_index {
            0 => {
                let start = (0..count)
                    .max_by_key(|start| {
                        (
                            self.window_score_at(&sequence, *start),
                            usize::MAX.saturating_sub(*start),
                        )
                    })
                    .filter(|start| self.window_score_at(&sequence, *start) > 0)?;
                Some(
                    sequence
                        .get(start..start.saturating_add(DESTROY_WINDOW).min(count))?
                        .to_vec(),
                )
            }
            1 => {
                let excess = self.option_excess(&sequence);
                let (option, total) = excess
                    .iter()
                    .enumerate()
                    .max_by_key(|(index, total)| (**total, usize::MAX.saturating_sub(*index)))?;
                if *total == 0 {
                    return None;
                }
                let mut rng = DeterministicRng::with_stream(
                    seed,
                    format!("{}:violating-option:{iteration}", self.fixture),
                );
                let carriers: Vec<usize> = (0..self.car_count())
                    .filter(|car| self.has_option(*car, option))
                    .collect();
                let mut chosen = Vec::new();
                let target = DESTROY_WINDOW.min(carriers.len());
                while chosen.len() < target {
                    let pick = rng.choose_index(carriers.len())?;
                    let car = carriers.get(pick).copied()?;
                    if !chosen.contains(&car) {
                        chosen.push(car);
                    }
                }
                Some(chosen)
            }
            2 => {
                let mut rng = DeterministicRng::with_stream(
                    seed,
                    format!("{}:random-cars:{iteration}", self.fixture),
                );
                let mut chosen = Vec::new();
                let target = DESTROY_WINDOW.min(count);
                while chosen.len() < target {
                    let car = rng.choose_index(count)?;
                    if !chosen.contains(&car) {
                        chosen.push(car);
                    }
                }
                Some(chosen)
            }
            _other => None,
        }
    }

    fn repair(&self, free: &[usize], values: &mut [i64]) {
        let mut freed: Vec<usize> = free.to_vec();
        freed.sort_unstable();
        freed.dedup();
        // Most option-laden cars first: they are the hardest to place.
        freed.sort_by_key(|car| (u32::MAX.saturating_sub(self.option_count(*car)), *car));
        let mut sequence: Vec<usize> = self
            .sequence(values)
            .into_iter()
            .filter(|car| !freed.contains(car))
            .collect();
        for car in freed {
            let mut best: Option<(i64, i64, usize)> = None;
            let positions = sequence.len().saturating_add(1);
            let viable: Vec<usize> = (0..positions)
                .filter(|position| has_viable_gap(values, &sequence, *position))
                .collect();
            for position in viable {
                sequence.insert(position, car);
                let (total, squared) = self.window_excess(&sequence);
                sequence.remove(position);
                if best.is_none_or(|(best_total, best_squared, _)| {
                    (total, squared) < (best_total, best_squared)
                }) {
                    best = Some((total, squared, position));
                }
            }
            let position = best.map_or(0, |(_, _, position)| position);
            let key = insertion_key(values, &sequence, position);
            if let Some(value) = values.get_mut(car) {
                *value = key;
            }
            sequence.insert(position.min(sequence.len()), car);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_is_deterministic_and_initially_violating() {
        let first = generate(31, 40);
        let second = generate(31, 40);
        assert_eq!(first.car_options, second.car_options);
        let seed_score = first.score(&first.initial_values());
        assert!(
            seed_score.score.values().first().copied().unwrap_or(0) > 0,
            "generated sequence must start with capacity excess"
        );
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig {
            cases: 32,
            ..proptest::prelude::ProptestConfig::default()
        })]

        /// Same key-uniqueness invariant as the TSP fixture: greedy
        /// reinsertion must always realize the position it chose.
        #[test]
        fn keys_stay_unique_under_repeated_destroy_and_repair(
            instance_seed in 0_u64..1_000,
            run_seed in 0_u64..1_000,
            size in 10_usize..40,
        ) {
            let domain = generate(instance_seed, size);
            let mut values = domain.initial_values();
            for cycle in 0..60_u64 {
                for operator in 0..3 {
                    let Some(free) = domain.destroy(operator, &values, cycle, run_seed) else {
                        continue;
                    };
                    domain.repair(&free, &mut values);
                    let mut keys = values.clone();
                    keys.sort_unstable();
                    keys.dedup();
                    proptest::prop_assert_eq!(
                        keys.len(),
                        values.len(),
                        "cycle {} operator {} produced a key collision",
                        cycle,
                        operator
                    );
                }
            }
        }
    }

    #[test]
    fn worst_window_repair_does_not_increase_total_excess() {
        let domain = generate(31, 40);
        let mut values = domain.initial_values();
        let before = domain.score(&values);
        let Some(free) = domain.destroy(0, &values, 0, 7) else {
            panic!("initially violating instance must expose a worst window");
        };
        domain.repair(&free, &mut values);
        let after = domain.score(&values);
        assert!(
            after.score.values().first() <= before.score.values().first(),
            "greedy reinsertion must not increase total excess"
        );
    }
}
