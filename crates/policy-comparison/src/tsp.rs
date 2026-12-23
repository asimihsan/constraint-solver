// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Tier-A random Euclidean TSP fixture with a random-key tour encoding.
//!
//! Each city's entity slot holds an integer sort key; the tour visits cities
//! in ascending `(key, index)` order and returns to the start. Destroy frees
//! city keys; repair removes the freed cities and greedily reinserts each at
//! the cheapest position, assigning midpoint keys so frozen cities keep their
//! values.

use constraint_solver_core::{DeterministicRng, EvaluatedScore, ReproducibleRng as _, ScoreSchema};

use crate::archetype::OperatorArchetype;
use crate::harness::{ComparisonDomain, OperatorSpec};
use crate::keyspace::{KEY_GAP, has_viable_gap, insertion_key};
use crate::scoring::{comparison_schema, comparison_score};

const COORD_SPAN: u64 = 1024;
const DISTANCE_SCALE: u64 = 1_000_000;

/// Generated Euclidean TSP instance.
#[derive(Clone)]
pub struct TspDomain {
    fixture: String,
    coordinates: Vec<(i64, i64)>,
    initial_keys: Vec<i64>,
    destroy_size: usize,
    schema: ScoreSchema,
}

/// Generates a seeded instance with `size` cities.
pub fn generate(instance_seed: u64, size: usize) -> TspDomain {
    let mut rng = DeterministicRng::with_stream(instance_seed, "tier-a:euclidean-tsp");
    let count = size.max(4);
    let mut coordinates = Vec::with_capacity(count);
    for _city in 0..count {
        let x = i64::try_from(rng.choose_u64_below(COORD_SPAN).unwrap_or(0)).unwrap_or(0);
        let y = i64::try_from(rng.choose_u64_below(COORD_SPAN).unwrap_or(0)).unwrap_or(0);
        coordinates.push((x, y));
    }
    // Random initial tour: assign key ranks in a seeded shuffle order.
    let mut order: Vec<usize> = (0..count).collect();
    for position in (1..count).rev() {
        let swap_with = rng.choose_index(position.saturating_add(1)).unwrap_or(0);
        order.swap(position, swap_with);
    }
    let mut initial_keys = vec![0_i64; count];
    for (rank, city) in order.iter().enumerate() {
        if let Some(key) = initial_keys.get_mut(*city) {
            *key = i64::try_from(rank.saturating_add(1))
                .unwrap_or(i64::MAX)
                .saturating_mul(KEY_GAP);
        }
    }
    let destroy_size = count.wrapping_shr(3).max(3);
    TspDomain {
        fixture: format!("tier-a:euclidean-tsp:n{count}"),
        coordinates,
        initial_keys,
        destroy_size,
        schema: comparison_schema("euclidean-tsp"),
    }
}

impl TspDomain {
    const fn city_count(&self) -> usize {
        self.coordinates.len()
    }

    fn distance(&self, left: usize, right: usize) -> i64 {
        let (Some(&(left_x, left_y)), Some(&(right_x, right_y))) =
            (self.coordinates.get(left), self.coordinates.get(right))
        else {
            return 0;
        };
        let dx = left_x.abs_diff(right_x);
        let dy = left_y.abs_diff(right_y);
        let squared = dx
            .saturating_mul(dx)
            .saturating_add(dy.saturating_mul(dy))
            .saturating_mul(DISTANCE_SCALE);
        i64::try_from(squared.isqrt()).unwrap_or(i64::MAX)
    }

    /// Cities in ascending `(key, index)` order.
    fn tour(&self, values: &[i64]) -> Vec<usize> {
        let mut tour: Vec<usize> = (0..self.city_count()).collect();
        tour.sort_by_key(|city| (values.get(*city).copied().unwrap_or(i64::MAX), *city));
        tour
    }

    fn tour_length(&self, tour: &[usize]) -> i64 {
        if tour.len() < 2 {
            return 0;
        }
        let mut total = 0_i64;
        for window in tour.windows(2) {
            if let [left, right] = window {
                total = total.saturating_add(self.distance(*left, *right));
            }
        }
        if let (Some(first), Some(last)) = (tour.first(), tour.last()) {
            total = total.saturating_add(self.distance(*last, *first));
        }
        total
    }

    /// Greedy cheapest insertion of `city` into `tour`, restricted to
    /// positions whose key gap can still realize the chosen order.
    fn cheapest_position(&self, tour: &[usize], values: &[i64], city: usize) -> (usize, i64) {
        let mut best = (0_usize, i64::MAX);
        let positions = tour.len().saturating_add(1);
        for position in (0..positions).filter(|position| has_viable_gap(values, tour, *position)) {
            let previous = position
                .checked_sub(1)
                .and_then(|index| tour.get(index))
                .or_else(|| tour.last());
            let next = tour.get(position).or_else(|| tour.first());
            let added = match (previous, next) {
                (Some(before), Some(after)) => self
                    .distance(*before, city)
                    .saturating_add(self.distance(city, *after))
                    .saturating_sub(self.distance(*before, *after)),
                _empty_tour => 0,
            };
            if added < best.1 {
                best = (position, added);
            }
        }
        best
    }
}

impl ComparisonDomain for TspDomain {
    fn fixture_name(&self) -> &str {
        &self.fixture
    }

    fn entity_prefix(&self) -> &'static str {
        "city-key"
    }

    fn entity_count(&self) -> usize {
        self.city_count()
    }

    fn initial_values(&self) -> Vec<i64> {
        self.initial_keys.clone()
    }

    fn score(&self, values: &[i64]) -> EvaluatedScore {
        comparison_score(&self.schema, 0, self.tour_length(&self.tour(values)))
    }

    fn operators(&self) -> Vec<OperatorSpec> {
        vec![
            OperatorSpec {
                id: "segment",
                static_weight: 2,
                archetype: OperatorArchetype::Related,
            },
            OperatorSpec {
                id: "worst-edges",
                static_weight: 3,
                archetype: OperatorArchetype::Targeted,
            },
            OperatorSpec {
                id: "random-cities",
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
        let tour = self.tour(values);
        let count = tour.len();
        match operator_index {
            0 => {
                let mut rng = DeterministicRng::with_stream(
                    seed,
                    format!("{}:segment:{iteration}", self.fixture),
                );
                let start = rng.choose_index(count)?;
                Some(
                    (0..self.destroy_size)
                        .filter_map(|offset| {
                            tour.get(start.saturating_add(offset).checked_rem(count)?)
                                .copied()
                        })
                        .collect(),
                )
            }
            1 => {
                let mut incident: Vec<(i64, usize)> = (0..count)
                    .map(|position| {
                        let city = tour.get(position).copied().unwrap_or(0);
                        let previous = tour
                            .get(
                                position
                                    .checked_sub(1)
                                    .unwrap_or_else(|| count.saturating_sub(1)),
                            )
                            .copied()
                            .unwrap_or(city);
                        let next = tour
                            .get(position.saturating_add(1).checked_rem(count).unwrap_or(0))
                            .copied()
                            .unwrap_or(city);
                        (
                            self.distance(previous, city)
                                .saturating_add(self.distance(city, next)),
                            city,
                        )
                    })
                    .collect();
                incident.sort_by_key(|(length, city)| (i64::MAX.saturating_sub(*length), *city));
                Some(
                    incident
                        .iter()
                        .take(self.destroy_size)
                        .map(|(_, city)| *city)
                        .collect(),
                )
            }
            2 => {
                let mut rng = DeterministicRng::with_stream(
                    seed,
                    format!("{}:random-cities:{iteration}", self.fixture),
                );
                let mut chosen = Vec::new();
                while chosen.len() < self.destroy_size.min(count) {
                    let city = rng.choose_index(count)?;
                    if !chosen.contains(&city) {
                        chosen.push(city);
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
        let mut tour: Vec<usize> = self
            .tour(values)
            .into_iter()
            .filter(|city| !freed.contains(city))
            .collect();
        // Insert the city with the cheapest available insertion first so
        // later, harder cities still see accurate marginal costs.
        let mut remaining = freed;
        while !remaining.is_empty() {
            let mut best: Option<(i64, usize, usize, usize)> = None;
            for (slot, city) in remaining.iter().enumerate() {
                let (position, added) = self.cheapest_position(&tour, values, *city);
                if best.is_none_or(|(cost, best_city, _, _)| (added, *city) < (cost, best_city)) {
                    best = Some((added, *city, position, slot));
                }
            }
            let Some((_, city, position, slot)) = best else {
                break;
            };
            let key = insertion_key(values, &tour, position);
            if let Some(value) = values.get_mut(city) {
                *value = key;
            }
            tour.insert(position.min(tour.len()), city);
            remaining.swap_remove(slot);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_is_deterministic() {
        let first = generate(23, 32);
        let second = generate(23, 32);
        assert_eq!(first.coordinates, second.coordinates);
        assert_eq!(first.initial_keys, second.initial_keys);
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig {
            cases: 32,
            ..proptest::prelude::ProptestConfig::default()
        })]

        /// Repeated destroy/repair cycles must never collide random keys:
        /// a collision would let the `(key, index)` tie-break realize a
        /// different order than greedy repair chose.
        #[test]
        fn keys_stay_unique_under_repeated_destroy_and_repair(
            instance_seed in 0_u64..1_000,
            run_seed in 0_u64..1_000,
            size in 6_usize..32,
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
    fn repair_reinserts_all_cities_and_does_not_lengthen_a_greedy_segment() {
        let domain = generate(23, 32);
        let mut values = domain.initial_values();
        let before = domain.score(&values);
        let free = domain
            .destroy(1, &values, 0, 7)
            .unwrap_or_else(|| vec![0, 1, 2]);
        domain.repair(&free, &mut values);
        let tour = domain.tour(&values);
        assert_eq!(tour.len(), domain.city_count());
        let after = domain.score(&values);
        assert!(
            after.score.values().get(1) <= before.score.values().get(1),
            "worst-edge repair must not lengthen the tour"
        );
    }
}
