// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Tier-D machine-reassignment fixture (ROADEF/EURO Challenge 2012 style).
//!
//! Processes with multi-resource demands are assigned to machines with
//! per-resource capacities. Hard constraints: capacity per resource on every
//! machine, and processes of one service must run on distinct machines. The
//! objective is load cost above each machine's safety capacity plus a move
//! cost against the generated original assignment. One entity slot per
//! process holds its machine index.
//!
//! This is the DENSE half of the tier-D structure ablation: every process
//! couples to every machine through shared multi-resource capacities and to
//! its service peers through conflicts, so constraint-graph neighborhoods are
//! global. The sparse half is [`crate::steel_mill`], which shares the same
//! (violations, waste-cost) objective vocabulary.

use constraint_solver_core::{DeterministicRng, EvaluatedScore, ReproducibleRng as _, ScoreSchema};

use crate::archetype::OperatorArchetype;
use crate::harness::{ComparisonDomain, OperatorSpec};
use crate::scoring::{comparison_schema, comparison_score};

/// Resources tracked per machine (CPU and memory analogue).
const RESOURCE_COUNT: usize = 2;
/// Per-unit cost of load above the safety capacity.
const LOAD_COST_WEIGHT: i64 = 3;
/// Cost of one process running away from its original machine.
const MOVE_COST: i64 = 2;
/// Largest service size in generated instances.
const MAX_SERVICE_SIZE: u64 = 3;
/// Processes freed by the random destroy operator.
const RANDOM_PROCESS_COUNT: usize = 3;

/// Generated machine-reassignment instance.
#[derive(Clone)]
pub struct MachineReassignmentDomain {
    fixture: String,
    /// `demands[process][resource]`.
    demands: Vec<[i64; RESOURCE_COUNT]>,
    services: Vec<usize>,
    machine_count: usize,
    /// Hard capacity per resource (identical machines).
    capacity: [i64; RESOURCE_COUNT],
    /// Safety capacity per resource (load above it costs).
    safety: [i64; RESOURCE_COUNT],
    original: Vec<i64>,
    schema: ScoreSchema,
}

/// Generates a seeded instance with `size` processes.
pub fn generate(instance_seed: u64, size: usize) -> MachineReassignmentDomain {
    let mut rng = DeterministicRng::with_stream(instance_seed, "tier-d:machine-reassignment");
    let count = size.max(4);
    let machine_count = count.wrapping_shr(2).max(2);
    let mut demands = Vec::with_capacity(count);
    let mut services = Vec::with_capacity(count);
    let mut original = Vec::with_capacity(count);
    let mut service = 0_usize;
    let mut remaining_in_service = 0_u64;
    for _process in 0..count {
        let mut demand = [0_i64; RESOURCE_COUNT];
        for slot in &mut demand {
            let units = rng.choose_u64_below(9).unwrap_or(0).saturating_add(1);
            *slot = i64::try_from(units).unwrap_or(1);
        }
        demands.push(demand);
        if remaining_in_service == 0 {
            service = service.saturating_add(1);
            remaining_in_service = rng
                .choose_u64_below(MAX_SERVICE_SIZE)
                .unwrap_or(0)
                .saturating_add(1);
        }
        services.push(service);
        remaining_in_service = remaining_in_service.saturating_sub(1);
        let machine = rng
            .choose_u64_below(u64::try_from(machine_count).unwrap_or(2))
            .unwrap_or(0);
        original.push(i64::try_from(machine).unwrap_or(0));
    }
    // Capacity sized to ~110% of a perfectly balanced load so the random
    // original assignment reliably violates somewhere; safety at ~70%.
    let mut capacity = [0_i64; RESOURCE_COUNT];
    let mut safety = [0_i64; RESOURCE_COUNT];
    let wide_machines = i64::try_from(machine_count).unwrap_or(2).max(1);
    for resource in 0..RESOURCE_COUNT {
        let total: i64 = demands
            .iter()
            .map(|demand| demand.get(resource).copied().unwrap_or(0))
            .fold(0_i64, i64::saturating_add);
        let balanced = total.checked_div(wide_machines).unwrap_or(0).max(1);
        capacity[resource] = balanced
            .saturating_mul(11)
            .checked_div(10)
            .unwrap_or(balanced);
        safety[resource] = balanced
            .saturating_mul(7)
            .checked_div(10)
            .unwrap_or(balanced);
    }
    MachineReassignmentDomain {
        fixture: format!("tier-d:machine-reassignment:n{count}"),
        demands,
        services,
        machine_count,
        capacity,
        safety,
        original,
        schema: comparison_schema("machine-reassignment"),
    }
}

impl MachineReassignmentDomain {
    fn machine_of(&self, values: &[i64], process: usize) -> Option<usize> {
        let value = values.get(process)?;
        let Ok(machine) = usize::try_from(*value) else {
            return None;
        };
        Some(machine.min(self.machine_count.saturating_sub(1)))
    }

    /// `usage[machine][resource]` for one assignment.
    fn usage(&self, values: &[i64]) -> Vec<[i64; RESOURCE_COUNT]> {
        let mut usage = vec![[0_i64; RESOURCE_COUNT]; self.machine_count];
        for process in 0..self.entity_count() {
            let Some(machine) = self.machine_of(values, process) else {
                continue;
            };
            let (Some(machine_usage), Some(demand)) =
                (usage.get_mut(machine), self.demands.get(process))
            else {
                continue;
            };
            for resource in 0..RESOURCE_COUNT {
                machine_usage[resource] = machine_usage[resource].saturating_add(demand[resource]);
            }
        }
        usage
    }

    /// Count of same-service pairs sharing one machine.
    fn service_conflicts(&self, values: &[i64]) -> i64 {
        let count = self.entity_count();
        let mut conflicts = 0_i64;
        for left in 0..count {
            for right in left.saturating_add(1)..count {
                if self.services.get(left) == self.services.get(right)
                    && self.machine_of(values, left).is_some()
                    && self.machine_of(values, left) == self.machine_of(values, right)
                {
                    conflicts = conflicts.saturating_add(1);
                }
            }
        }
        conflicts
    }

    fn capacity_violations(&self, usage: &[[i64; RESOURCE_COUNT]]) -> i64 {
        usage.iter().fold(0_i64, |total, machine_usage| {
            (0..RESOURCE_COUNT).fold(total, |sum, resource| {
                sum.saturating_add(
                    machine_usage[resource]
                        .saturating_sub(self.capacity[resource])
                        .max(0),
                )
            })
        })
    }

    fn load_cost(&self, usage: &[[i64; RESOURCE_COUNT]]) -> i64 {
        usage.iter().fold(0_i64, |total, machine_usage| {
            (0..RESOURCE_COUNT).fold(total, |sum, resource| {
                sum.saturating_add(
                    machine_usage[resource]
                        .saturating_sub(self.safety[resource])
                        .max(0)
                        .saturating_mul(LOAD_COST_WEIGHT),
                )
            })
        })
    }

    fn move_cost(&self, values: &[i64]) -> i64 {
        values
            .iter()
            .zip(&self.original)
            .filter(|(value, original)| value != original)
            .count()
            .try_into()
            .map_or(i64::MAX, |moved: i64| moved.saturating_mul(MOVE_COST))
    }

    /// Per-machine total violation contribution (capacity + conflicts).
    fn machine_violation_totals(&self, values: &[i64]) -> Vec<i64> {
        let usage = self.usage(values);
        let mut totals: Vec<i64> = usage
            .iter()
            .map(|machine_usage| {
                (0..RESOURCE_COUNT).fold(0_i64, |sum, resource| {
                    sum.saturating_add(
                        machine_usage[resource]
                            .saturating_sub(self.capacity[resource])
                            .max(0),
                    )
                })
            })
            .collect();
        let count = self.entity_count();
        for left in 0..count {
            for right in left.saturating_add(1)..count {
                if self.services.get(left) != self.services.get(right) {
                    continue;
                }
                let (Some(machine), Some(other)) = (
                    self.machine_of(values, left),
                    self.machine_of(values, right),
                ) else {
                    continue;
                };
                if machine != other {
                    continue;
                }
                if let Some(total) = totals.get_mut(machine) {
                    *total = total.saturating_add(1);
                }
            }
        }
        totals
    }

    fn processes_on(&self, values: &[i64], machine: usize) -> Vec<usize> {
        (0..self.entity_count())
            .filter(|process| self.machine_of(values, *process) == Some(machine))
            .collect()
    }
}

impl ComparisonDomain for MachineReassignmentDomain {
    fn fixture_name(&self) -> &str {
        &self.fixture
    }

    fn entity_prefix(&self) -> &'static str {
        "process"
    }

    fn entity_count(&self) -> usize {
        self.demands.len()
    }

    fn initial_values(&self) -> Vec<i64> {
        self.original.clone()
    }

    fn score(&self, values: &[i64]) -> EvaluatedScore {
        let usage = self.usage(values);
        let violations = self
            .capacity_violations(&usage)
            .saturating_add(self.service_conflicts(values));
        let objective = self
            .load_cost(&usage)
            .saturating_add(self.move_cost(values));
        comparison_score(&self.schema, violations, objective)
    }

    fn operators(&self) -> Vec<OperatorSpec> {
        vec![
            OperatorSpec {
                id: "overloaded-machine",
                static_weight: 3,
                archetype: OperatorArchetype::Targeted,
            },
            OperatorSpec {
                id: "conflicted-service",
                static_weight: 2,
                archetype: OperatorArchetype::Related,
            },
            OperatorSpec {
                id: "random-processes",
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
                let totals = self.machine_violation_totals(values);
                let (machine, total) = totals
                    .iter()
                    .enumerate()
                    .max_by_key(|(index, total)| (**total, usize::MAX.saturating_sub(*index)))?;
                (*total > 0).then(|| self.processes_on(values, machine))
            }
            1 => {
                let count = self.entity_count();
                for left in 0..count {
                    for right in left.saturating_add(1)..count {
                        if self.services.get(left) == self.services.get(right)
                            && self.machine_of(values, left).is_some()
                            && self.machine_of(values, left) == self.machine_of(values, right)
                        {
                            // Free the whole conflicted service.
                            let service = self.services.get(left)?;
                            return Some(
                                (0..count)
                                    .filter(|process| self.services.get(*process) == Some(service))
                                    .collect(),
                            );
                        }
                    }
                }
                None
            }
            2 => {
                let mut rng = DeterministicRng::with_stream(
                    seed,
                    format!("{}:random-processes:{iteration}", self.fixture),
                );
                let mut freed = Vec::new();
                for _pick in 0..RANDOM_PROCESS_COUNT.min(self.entity_count()) {
                    let Some(process) = rng.choose_index(self.entity_count()) else {
                        continue;
                    };
                    if !freed.contains(&process) {
                        freed.push(process);
                    }
                }
                (!freed.is_empty()).then_some(freed)
            }
            _other => None,
        }
    }

    fn repair(&self, free: &[usize], values: &mut [i64]) {
        // Heaviest-first greedy: each process takes the machine minimizing
        // added (violations, load-plus-move cost), ties toward index 0.
        let mut processes: Vec<usize> = free.to_vec();
        processes.sort_unstable();
        processes.dedup();
        processes.sort_by_key(|process| {
            std::cmp::Reverse(self.demands.get(*process).map_or(0, |demand| {
                demand
                    .iter()
                    .fold(0_i64, |sum, unit| sum.saturating_add(*unit))
            }))
        });
        for process in processes {
            if let Some(value) = values.get_mut(process) {
                *value = -1;
            }
            let usage = self.usage(values);
            let mut best: Option<((i64, i64), usize)> = None;
            for machine in 0..self.machine_count {
                let (Some(machine_usage), Some(demand)) =
                    (usage.get(machine), self.demands.get(process))
                else {
                    continue;
                };
                let mut violations = 0_i64;
                let mut cost = 0_i64;
                for resource in 0..RESOURCE_COUNT {
                    let loaded = machine_usage[resource].saturating_add(demand[resource]);
                    violations = violations
                        .saturating_add(loaded.saturating_sub(self.capacity[resource]).max(0));
                    cost = cost.saturating_add(
                        loaded
                            .saturating_sub(self.safety[resource])
                            .max(0)
                            .saturating_mul(LOAD_COST_WEIGHT),
                    );
                }
                let service = self.services.get(process);
                let conflict = (0..self.entity_count()).any(|other| {
                    other != process
                        && self.services.get(other) == service
                        && self.machine_of(values, other) == Some(machine)
                });
                if conflict {
                    violations = violations.saturating_add(1);
                }
                if self.original.get(process) != Some(&i64::try_from(machine).unwrap_or(-1)) {
                    cost = cost.saturating_add(MOVE_COST);
                }
                if best.is_none_or(|(best_cost, _)| (violations, cost) < best_cost) {
                    best = Some(((violations, cost), machine));
                }
            }
            if let (Some(value), Some((_, machine))) = (values.get_mut(process), best) {
                *value = i64::try_from(machine).unwrap_or(0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_is_deterministic_and_pressured() {
        let first = generate(31, 40);
        let second = generate(31, 40);
        assert_eq!(first.demands, second.demands);
        assert_eq!(first.services, second.services);
        assert_eq!(first.original, second.original);
        let seed_score = first.score(&first.initial_values());
        assert!(
            seed_score.score.values().first().copied().unwrap_or(0) > 0,
            "random original assignment must start with violations"
        );
    }

    #[test]
    fn repair_reduces_the_most_violated_machine() {
        let domain = generate(31, 40);
        let mut values = domain.initial_values();
        let before = domain.score(&values);
        let free = domain
            .destroy(0, &values, 0, 7)
            .expect("pressured instance has an overloaded machine");
        domain.repair(&free, &mut values);
        let after = domain.score(&values);
        assert!(
            after.score.values().first() <= before.score.values().first(),
            "repairing the worst machine must not add violations"
        );
    }
}
