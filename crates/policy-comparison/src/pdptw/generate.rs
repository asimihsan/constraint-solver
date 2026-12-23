// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Seeded PDPTW instance generation (see the parent module for the domain
//! semantics): coordinates, demands, reference-route-derived time windows,
//! and the shuffled initial key assignment.

use constraint_solver_core::{DeterministicRng, ReproducibleRng as _};

use super::{PdptwDomain, manhattan};
use crate::keyspace::KEY_GAP;
use crate::scoring::comparison_schema;

/// Latest slack added after the seed-route arrival to form the due time.
/// Wide enough that many stop orders stay feasible and travel distance (not
/// window juggling alone) differentiates policies.
const LATE_SLACK_SPAN: u64 = 40;
/// Earliest slack subtracted from the seed-route arrival for the ready time.
const EARLY_SLACK_SPAN: u64 = 24;

/// Generates a seeded instance with `size` requests (`2 * size` stops).
pub fn generate(instance_seed: u64, size: usize) -> PdptwDomain {
    let request_count = size.max(2);
    let stop_count = request_count.saturating_mul(2);
    let mut rng = DeterministicRng::with_stream(instance_seed, "tier-c:pdptw");
    let span = u64::try_from(request_count)
        .unwrap_or(4)
        .saturating_mul(3)
        .max(8);
    let mut coords = Vec::with_capacity(stop_count);
    for _stop in 0..stop_count {
        let x = i64::try_from(rng.choose_u64_below(span).unwrap_or(0)).unwrap_or(0);
        let y = i64::try_from(rng.choose_u64_below(span).unwrap_or(0)).unwrap_or(0);
        coords.push((x, y));
    }
    let mut demands = Vec::with_capacity(request_count);
    for _request in 0..request_count {
        let demand = rng.choose_u64_below(3).unwrap_or(0).saturating_add(1);
        demands.push(i64::try_from(demand).unwrap_or(1));
    }
    // Reference route: pickup 0, delivery 0, pickup 1, delivery 1, ...
    // Windows derive from it, so a feasible route is known to exist; the
    // search itself starts from a seeded shuffle (below), which almost
    // surely breaks precedence and windows and creates repair pressure.
    let mut seed_route = Vec::with_capacity(stop_count);
    for request in 0..request_count {
        seed_route.push(request);
        seed_route.push(request_count.saturating_add(request));
    }
    // Windows around the seed-route arrivals keep the seed time-feasible.
    let arrivals = seed_arrivals(&coords, &seed_route);
    let mut ready = vec![0_i64; stop_count];
    let mut due = vec![0_i64; stop_count];
    for (stop, arrival) in arrivals {
        let early = i64::try_from(rng.choose_u64_below(EARLY_SLACK_SPAN).unwrap_or(0)).unwrap_or(0);
        let late = i64::try_from(
            rng.choose_u64_below(LATE_SLACK_SPAN)
                .unwrap_or(0)
                .saturating_add(2),
        )
        .unwrap_or(2);
        if let Some(slot) = ready.get_mut(stop) {
            *slot = arrival.saturating_sub(early).max(0);
        }
        if let Some(slot) = due.get_mut(stop) {
            *slot = arrival.saturating_add(late);
        }
    }
    // Fisher-Yates shuffle of the stop ranks for the initial assignment.
    let mut shuffled = seed_route;
    for index in (1..shuffled.len()).rev() {
        let swap_with = rng.choose_index(index.saturating_add(1)).unwrap_or(index);
        shuffled.swap(index, swap_with);
    }
    let mut initial_keys = vec![0_i64; stop_count];
    for (rank, stop) in shuffled.iter().enumerate() {
        if let Some(key) = initial_keys.get_mut(*stop) {
            *key = i64::try_from(rank).unwrap_or(0).saturating_mul(KEY_GAP);
        }
    }
    PdptwDomain {
        fixture: format!("tier-c:pdptw:n{request_count}"),
        coords,
        demands,
        ready,
        due,
        initial_keys,
        schema: comparison_schema("pdptw"),
    }
}

/// Depot-relative arrival times along an explicit stop sequence.
fn seed_arrivals(coords: &[(i64, i64)], route: &[usize]) -> Vec<(usize, i64)> {
    let mut position = (0_i64, 0_i64);
    let mut clock = 0_i64;
    let mut arrivals = Vec::with_capacity(route.len());
    for stop in route {
        let Some(coord) = coords.get(*stop).copied() else {
            continue;
        };
        clock = clock.saturating_add(manhattan(position, coord));
        arrivals.push((*stop, clock));
        position = coord;
    }
    arrivals
}
