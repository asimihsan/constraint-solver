// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Tier-C pickup-and-delivery with time windows (PDPTW, Ropke & Pisinger
//! 2006 style), simplified to a single vehicle so the state stays a dense
//! integer vector.
//!
//! Each request contributes two stops (pickup then delivery); one entity slot
//! per stop holds a random key and the route is the stops sorted by
//! `(key, slot)` (see [`crate::keyspace`]). Hard constraints: pickup precedes
//! its delivery, running load stays within vehicle capacity, and arrivals meet
//! stop due times (early arrivals wait for the ready time). The objective is
//! total Manhattan travel distance from the depot through the route.
//!
//! Windows derive from a known-feasible reference route with seeded slack;
//! the search starts from a seeded shuffle of that route, so a feasible
//! assignment always exists and the start is pressured, not over-constrained.

use constraint_solver_core::{DeterministicRng, EvaluatedScore, ReproducibleRng as _, ScoreSchema};

use crate::archetype::OperatorArchetype;
use crate::harness::{ComparisonDomain, OperatorSpec};
use crate::keyspace::{has_viable_gap, insertion_key};
use crate::scoring::comparison_score;

mod generate;
pub use generate::generate;

/// Vehicle capacity in demand units.
const CAPACITY: i64 = 5;
/// Requests freed by the random destroy operator.
const RANDOM_REQUEST_COUNT: usize = 2;
/// Spatially nearest stops anchoring the insertion-candidate scan.
const NEAREST_ANCHORS: usize = 4;
/// Generated single-vehicle PDPTW instance.
#[derive(Clone)]
pub struct PdptwDomain {
    fixture: String,
    /// Stop coordinates: pickup of request `r` at slot `r`, delivery at
    /// slot `request_count + r`.
    coords: Vec<(i64, i64)>,
    /// Demand per request (positive at pickup, negative at delivery).
    demands: Vec<i64>,
    /// Ready time per stop (arrivals wait until this).
    ready: Vec<i64>,
    /// Due time per stop (arrivals past this are late).
    due: Vec<i64>,
    initial_keys: Vec<i64>,
    schema: ScoreSchema,
}

fn manhattan(from: (i64, i64), to: (i64, i64)) -> i64 {
    i64::try_from(from.0.abs_diff(to.0).saturating_add(from.1.abs_diff(to.1))).unwrap_or(i64::MAX)
}

/// `(violations, distance)` cost of one candidate insertion.
type InsertionCost = (i64, i64);
/// `(pickup key, delivery key)` realizing one candidate insertion.
type InsertionKeys = (i64, i64);

/// One route evaluation: total violations, travel distance, and per-request
/// lateness attribution for the worst-lateness destroy operator.
struct RouteEvaluation {
    violations: i64,
    distance: i64,
    request_lateness: Vec<i64>,
}

impl PdptwDomain {
    const fn request_count(&self) -> usize {
        self.demands.len()
    }

    const fn stop_count(&self) -> usize {
        self.coords.len()
    }

    /// Request owning a stop slot (`slot % request_count`).
    fn request_of(&self, stop: usize) -> usize {
        stop.checked_rem(self.request_count()).unwrap_or(0)
    }

    const fn is_pickup(&self, stop: usize) -> bool {
        stop < self.request_count()
    }

    /// Route order realized by the keys: stops sorted by `(key, slot)`,
    /// excluding any slots listed in `skip`.
    fn route(&self, values: &[i64], skip: &[usize]) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.stop_count())
            .filter(|stop| !skip.contains(stop))
            .collect();
        order.sort_by_key(|stop| (values.get(*stop).copied().unwrap_or(0), *stop));
        order
    }

    fn evaluate_route(&self, route: &[usize]) -> RouteEvaluation {
        let mut position = (0_i64, 0_i64);
        let mut clock = 0_i64;
        let mut load = 0_i64;
        let mut distance = 0_i64;
        let mut violations = 0_i64;
        let mut request_lateness = vec![0_i64; self.request_count()];
        let mut picked = vec![false; self.request_count()];
        for stop in route {
            let Some(coord) = self.coords.get(*stop).copied() else {
                continue;
            };
            let leg = manhattan(position, coord);
            distance = distance.saturating_add(leg);
            clock = clock.saturating_add(leg);
            position = coord;
            let request = self.request_of(*stop);
            let demand = self.demands.get(request).copied().unwrap_or(0);
            if self.is_pickup(*stop) {
                load = load.saturating_add(demand);
                if let Some(flag) = picked.get_mut(request) {
                    *flag = true;
                }
            } else {
                load = load.saturating_sub(demand).max(0);
                if !picked.get(request).copied().unwrap_or(false) {
                    violations = violations.saturating_add(1);
                }
            }
            violations = violations.saturating_add(load.saturating_sub(CAPACITY).max(0));
            clock = clock.max(self.ready.get(*stop).copied().unwrap_or(0));
            let lateness = clock
                .saturating_sub(self.due.get(*stop).copied().unwrap_or(i64::MAX))
                .max(0);
            violations = violations.saturating_add(lateness);
            if let Some(total) = request_lateness.get_mut(request) {
                *total = total.saturating_add(lateness);
            }
        }
        RouteEvaluation {
            violations,
            distance,
            request_lateness,
        }
    }

    fn evaluate(&self, values: &[i64]) -> RouteEvaluation {
        self.evaluate_route(&self.route(values, &[]))
    }

    /// Both stop slots of a request: `[pickup, delivery]`.
    const fn request_slots(&self, request: usize) -> [usize; 2] {
        [request, self.request_count().saturating_add(request)]
    }

    /// Candidate insertion positions for a stop at `coord`: the route ends
    /// plus the slots around the [`NEAREST_ANCHORS`] spatially closest stops.
    ///
    /// Restricting the scan keeps insertion locally informed rather than
    /// globally optimal, so repair outcomes depend on the destroy sequence
    /// and the operator-selection policies stay distinguishable instead of
    /// all collapsing into one greedy fixed point.
    fn candidate_positions(
        &self,
        values: &[i64],
        route: &[usize],
        coord: (i64, i64),
    ) -> Vec<usize> {
        let mut ranked: Vec<(i64, usize)> = route
            .iter()
            .enumerate()
            .map(|(position, stop)| {
                let stop_coord = self.coords.get(*stop).copied().unwrap_or(coord);
                (manhattan(coord, stop_coord), position)
            })
            .collect();
        ranked.sort_unstable();
        let mut positions = vec![0, route.len()];
        for (_distance, position) in ranked.into_iter().take(NEAREST_ANCHORS) {
            positions.push(position);
            positions.push(position.saturating_add(1));
        }
        positions.sort_unstable();
        positions.dedup();
        positions.retain(|position| has_viable_gap(values, route, *position));
        positions
    }

    /// Reinserts one request's pickup and delivery at the best pair of
    /// candidate positions, treating every other slot as frozen at its
    /// current key.
    fn reinsert_request(&self, request: usize, values: &mut [i64]) {
        let [pickup, delivery] = self.request_slots(request);
        let base = self.route(values, &[pickup, delivery]);
        let pickup_coord = self.coords.get(pickup).copied().unwrap_or((0, 0));
        let delivery_coord = self.coords.get(delivery).copied().unwrap_or((0, 0));
        let mut best: Option<(InsertionCost, InsertionKeys)> = None;
        for pickup_position in self.candidate_positions(values, &base, pickup_coord) {
            let pickup_key = insertion_key(values, &base, pickup_position);
            let mut with_pickup = base.clone();
            with_pickup.insert(pickup_position, pickup);
            if let Some(slot) = values.get_mut(pickup) {
                *slot = pickup_key;
            }
            for delivery_position in self.candidate_positions(values, &with_pickup, delivery_coord)
            {
                if delivery_position <= pickup_position {
                    continue;
                }
                let delivery_key = insertion_key(values, &with_pickup, delivery_position);
                let mut candidate = with_pickup.clone();
                candidate.insert(delivery_position, delivery);
                if let Some(slot) = values.get_mut(delivery) {
                    *slot = delivery_key;
                }
                let evaluation = self.evaluate_route(&candidate);
                let cost = (evaluation.violations, evaluation.distance);
                if best.is_none_or(|(best_cost, _)| cost < best_cost) {
                    best = Some((cost, (pickup_key, delivery_key)));
                }
            }
        }
        if let Some((_, (pickup_key, delivery_key))) = best {
            if let Some(slot) = values.get_mut(pickup) {
                *slot = pickup_key;
            }
            if let Some(slot) = values.get_mut(delivery) {
                *slot = delivery_key;
            }
        }
    }
}

impl ComparisonDomain for PdptwDomain {
    fn fixture_name(&self) -> &str {
        &self.fixture
    }

    fn entity_prefix(&self) -> &'static str {
        "stop"
    }

    fn entity_count(&self) -> usize {
        self.stop_count()
    }

    fn initial_values(&self) -> Vec<i64> {
        self.initial_keys.clone()
    }

    fn score(&self, values: &[i64]) -> EvaluatedScore {
        let evaluation = self.evaluate(values);
        comparison_score(&self.schema, evaluation.violations, evaluation.distance)
    }

    fn operators(&self) -> Vec<OperatorSpec> {
        vec![
            OperatorSpec {
                id: "worst-lateness-request",
                static_weight: 3,
                archetype: OperatorArchetype::Targeted,
            },
            OperatorSpec {
                id: "related-requests",
                static_weight: 2,
                archetype: OperatorArchetype::Related,
            },
            OperatorSpec {
                id: "random-requests",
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
        match operator_index {
            0 => {
                let evaluation = self.evaluate(values);
                let (request, lateness) =
                    evaluation.request_lateness.iter().enumerate().max_by_key(
                        |(index, lateness)| (**lateness, usize::MAX.saturating_sub(*index)),
                    )?;
                (*lateness > 0).then(|| self.request_slots(request).to_vec())
            }
            1 => {
                // Shaw-style relatedness: a seeded anchor plus its nearest
                // other request by pickup distance.
                let mut rng = DeterministicRng::with_stream(
                    seed,
                    format!("{}:related-requests:{iteration}", self.fixture),
                );
                let anchor = rng.choose_index(self.request_count())?;
                let anchor_coord = self.coords.get(anchor).copied()?;
                let related = (0..self.request_count())
                    .filter(|request| *request != anchor)
                    .min_by_key(|request| {
                        let coord = self.coords.get(*request).copied().unwrap_or(anchor_coord);
                        (manhattan(anchor_coord, coord), *request)
                    })?;
                let mut freed = self.request_slots(anchor).to_vec();
                freed.extend(self.request_slots(related));
                Some(freed)
            }
            2 => {
                let mut rng = DeterministicRng::with_stream(
                    seed,
                    format!("{}:random-requests:{iteration}", self.fixture),
                );
                let mut freed = Vec::new();
                for _pick in 0..RANDOM_REQUEST_COUNT.min(self.request_count()) {
                    let Some(request) = rng.choose_index(self.request_count()) else {
                        continue;
                    };
                    for slot in self.request_slots(request) {
                        if !freed.contains(&slot) {
                            freed.push(slot);
                        }
                    }
                }
                (!freed.is_empty()).then_some(freed)
            }
            _other => None,
        }
    }

    fn repair(&self, free: &[usize], values: &mut [i64]) {
        // Requests are reinserted in ascending index order; each insertion
        // sees all other slots (including not-yet-reinserted freed ones) at
        // their current keys. Every destroy operator frees complete
        // pickup/delivery pairs, so rewriting both slots of each touched
        // request never mutates a non-freed slot.
        let mut requests: Vec<usize> = free.iter().map(|slot| self.request_of(*slot)).collect();
        requests.sort_unstable();
        requests.dedup();
        for request in requests {
            self.reinsert_request(request, values);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_is_deterministic_and_the_reference_route_is_time_feasible() {
        let first = generate(31, 8);
        let second = generate(31, 8);
        assert_eq!(first.initial_keys, second.initial_keys);
        assert_eq!(first.coords, second.coords);
        assert_eq!(first.due, second.due);
        // The pickup-then-delivery reference route the windows derive from
        // must be feasible, so a zero-violation assignment always exists.
        let mut reference = Vec::new();
        for request in 0..first.request_count() {
            let [pickup, delivery] = first.request_slots(request);
            reference.push(pickup);
            reference.push(delivery);
        }
        let evaluation = first.evaluate_route(&reference);
        assert_eq!(
            evaluation.violations, 0,
            "windows derive from the reference route, so it must be feasible"
        );
        assert!(evaluation.distance > 0);
    }

    #[test]
    fn the_shuffled_initial_assignment_starts_with_pressure() {
        let domain = generate(31, 8);
        let evaluation = domain.evaluate(&domain.initial_values());
        assert!(
            evaluation.violations > 0,
            "the seeded shuffle must break precedence or windows so the \
             search has work to do"
        );
    }

    #[test]
    fn precedence_and_lateness_are_counted_as_violations() {
        let domain = generate(31, 8);
        let mut values = domain.initial_values();
        // Swap request 0's pickup and delivery keys to force a precedence
        // violation (delivery visited first).
        let [pickup, delivery] = domain.request_slots(0);
        values.swap(pickup, delivery);
        let evaluation = domain.evaluate(&values);
        assert!(
            evaluation.violations > 0,
            "delivery-before-pickup must register as a violation"
        );
    }

    #[test]
    fn repair_reduces_violations_from_the_pressured_start() {
        let domain = generate(31, 8);
        let mut values = domain.initial_values();
        let before = domain.evaluate(&values);
        assert!(before.violations > 0);
        // Reinsert every request greedily; the known-feasible reference
        // route guarantees violation-free positions exist.
        let all_slots: Vec<usize> = (0..domain.stop_count()).collect();
        domain.repair(&all_slots, &mut values);
        let after = domain.evaluate(&values);
        assert!(
            after.violations < before.violations,
            "greedy pair reinsertion must reduce violations \
             (before {}, after {})",
            before.violations,
            after.violations
        );
    }
}
