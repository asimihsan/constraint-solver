// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Tier-C multi-agent path-finding analogue on a seeded obstacle gridworld
//! (BALANCE/MAPF-LNS style, Phan 2024 / Li 2021).
//!
//! Each agent owns a deterministic candidate-path set (BFS shortest path plus
//! seeded waypoint detours); one entity slot per agent holds its candidate
//! index. Hard constraints: no two agents share a cell at the same timestep
//! (vertex conflict) and no two agents swap cells across one step (edge
//! conflict); agents wait at their goal after arriving. The objective is the
//! sum of path lengths (flowtime analogue).

use constraint_solver_core::{DeterministicRng, EvaluatedScore, ReproducibleRng as _, ScoreSchema};

use crate::archetype::OperatorArchetype;
use crate::harness::{ComparisonDomain, OperatorSpec};
use crate::scoring::{comparison_schema, comparison_score};

/// Obstacle density in per-mille of grid cells.
const OBSTACLE_DENSITY_PER_MILLE: u64 = 150;
/// Candidate paths generated per agent.
const CANDIDATES_PER_AGENT: usize = 6;
/// Agents freed by the random destroy operator.
const RANDOM_AGENT_COUNT: usize = 2;

type Cell = (i64, i64);

/// Generated MAPF gridworld instance.
#[derive(Clone)]
pub struct MapfDomain {
    fixture: String,
    /// `paths[agent][candidate]` as timed cell sequences (start..=goal).
    paths: Vec<Vec<Vec<Cell>>>,
    initial_choice: Vec<i64>,
    schema: ScoreSchema,
}

/// Generates a seeded instance with `size` agents.
///
/// The grid side scales with the agent count; obstacles are seeded at ~15%
/// density and rejected when they disconnect any agent's start from its goal
/// (the salt loop below retries with fresh layouts, bounded).
pub fn generate(instance_seed: u64, size: usize) -> MapfDomain {
    let agent_count = size.max(2);
    let side = i64::try_from(
        u64::try_from(agent_count)
            .unwrap_or(4)
            .saturating_mul(6)
            .isqrt()
            .max(4),
    )
    .unwrap_or(4);
    for salt in 0..16_u64 {
        if let Some(domain) = try_generate(instance_seed, agent_count, side, salt) {
            return domain;
        }
    }
    // Last resort: an obstacle-free grid always connects.
    try_generate_free(instance_seed, agent_count, side)
}

fn try_generate(
    instance_seed: u64,
    agent_count: usize,
    side: i64,
    salt: u64,
) -> Option<MapfDomain> {
    let mut rng = DeterministicRng::with_stream(instance_seed, format!("tier-c:mapf:salt:{salt}"));
    let obstacles = seeded_obstacles(&mut rng, side);
    let endpoints = seeded_endpoints(&mut rng, side, agent_count, &obstacles)?;
    build_domain(instance_seed, agent_count, side, &obstacles, &endpoints)
}

fn try_generate_free(instance_seed: u64, agent_count: usize, side: i64) -> MapfDomain {
    let mut rng = DeterministicRng::with_stream(instance_seed, "tier-c:mapf:obstacle-free");
    let obstacles = Vec::new();
    let endpoints = seeded_endpoints(&mut rng, side, agent_count, &obstacles)
        .unwrap_or_else(|| fallback_endpoints(side, agent_count));
    build_domain(instance_seed, agent_count, side, &obstacles, &endpoints).unwrap_or_else(|| {
        MapfDomain {
            fixture: format!("tier-c:mapf:n{agent_count}"),
            paths: vec![vec![vec![(0, 0)]]; agent_count],
            initial_choice: vec![0; agent_count],
            schema: comparison_schema("mapf"),
        }
    })
}

/// Deterministic distinct endpoints on an obstacle-free grid: starts count
/// up from cell 0, goals count down from the last cell, so no two agents
/// share an endpoint while `2 * agent_count <= side * side`.
fn fallback_endpoints(side: i64, agent_count: usize) -> Vec<(Cell, Cell)> {
    let cells = side.saturating_mul(side).max(1);
    let cell_at = |index: i64| -> Cell {
        let clamped = index.rem_euclid(cells);
        (
            clamped.checked_div(side).unwrap_or(0),
            clamped.checked_rem(side).unwrap_or(0),
        )
    };
    (0..agent_count)
        .map(|agent| {
            let index = i64::try_from(agent).unwrap_or(0);
            (
                cell_at(index),
                cell_at(cells.saturating_sub(1).saturating_sub(index)),
            )
        })
        .collect()
}

fn seeded_obstacles(rng: &mut DeterministicRng, side: i64) -> Vec<Cell> {
    let mut obstacles = Vec::new();
    for x in 0..side {
        for y in 0..side {
            if rng.choose_u64_below(1_000).unwrap_or(1_000) < OBSTACLE_DENSITY_PER_MILLE {
                obstacles.push((x, y));
            }
        }
    }
    obstacles
}

/// Distinct free start/goal cells per agent; `None` when any pair is
/// unreachable through the obstacle layout.
fn seeded_endpoints(
    rng: &mut DeterministicRng,
    side: i64,
    agent_count: usize,
    obstacles: &[Cell],
) -> Option<Vec<(Cell, Cell)>> {
    let mut used: Vec<Cell> = Vec::new();
    let mut endpoints = Vec::with_capacity(agent_count);
    for _agent in 0..agent_count {
        let start = free_cell(rng, side, obstacles, &used)?;
        used.push(start);
        let goal = free_cell(rng, side, obstacles, &used)?;
        used.push(goal);
        bfs_path(start, goal, side, obstacles)?;
        endpoints.push((start, goal));
    }
    Some(endpoints)
}

fn free_cell(
    rng: &mut DeterministicRng,
    side: i64,
    obstacles: &[Cell],
    used: &[Cell],
) -> Option<Cell> {
    let side_u64 = u64::try_from(side).ok()?;
    for _attempt in 0_u32..256_u32 {
        let x = i64::try_from(rng.choose_u64_below(side_u64)?).ok()?;
        let y = i64::try_from(rng.choose_u64_below(side_u64)?).ok()?;
        let cell = (x, y);
        if !obstacles.contains(&cell) && !used.contains(&cell) {
            return Some(cell);
        }
    }
    None
}

/// Deterministic BFS shortest path (fixed neighbor order), start inclusive.
fn bfs_path(start: Cell, goal: Cell, side: i64, obstacles: &[Cell]) -> Option<Vec<Cell>> {
    if start == goal {
        return Some(vec![start]);
    }
    let mut queue = std::collections::VecDeque::from([start]);
    let mut parent: std::collections::BTreeMap<Cell, Cell> = std::collections::BTreeMap::new();
    parent.insert(start, start);
    while let Some(cell) = queue.pop_front() {
        for (dx, dy) in [(0, 1), (0, -1), (1, 0), (-1, 0)] {
            let next = (cell.0.saturating_add(dx), cell.1.saturating_add(dy));
            if next.0 < 0
                || next.1 < 0
                || next.0 >= side
                || next.1 >= side
                || obstacles.contains(&next)
                || parent.contains_key(&next)
            {
                continue;
            }
            parent.insert(next, cell);
            if next == goal {
                let mut path = vec![goal];
                let mut walk = goal;
                while walk != start {
                    walk = parent.get(&walk).copied()?;
                    path.push(walk);
                }
                path.reverse();
                return Some(path);
            }
            queue.push_back(next);
        }
    }
    None
}

fn build_domain(
    instance_seed: u64,
    agent_count: usize,
    side: i64,
    obstacles: &[Cell],
    endpoints: &[(Cell, Cell)],
) -> Option<MapfDomain> {
    let mut rng = DeterministicRng::with_stream(instance_seed, "tier-c:mapf:candidates");
    let mut paths = Vec::with_capacity(agent_count);
    for (start, goal) in endpoints {
        let shortest = bfs_path(*start, *goal, side, obstacles)?;
        let mut candidates = vec![shortest];
        let mut attempts = 0_usize;
        while candidates.len() < CANDIDATES_PER_AGENT && attempts < 64 {
            attempts = attempts.saturating_add(1);
            let Some(waypoint) = free_cell(&mut rng, side, obstacles, &[]) else {
                break;
            };
            let (Some(first_leg), Some(second_leg)) = (
                bfs_path(*start, waypoint, side, obstacles),
                bfs_path(waypoint, *goal, side, obstacles),
            ) else {
                continue;
            };
            let mut detour = first_leg;
            detour.extend(second_leg.into_iter().skip(1));
            if !candidates.contains(&detour) {
                candidates.push(detour);
            }
        }
        paths.push(candidates);
    }
    let initial_choice = vec![0_i64; agent_count];
    Some(MapfDomain {
        fixture: format!("tier-c:mapf:n{agent_count}"),
        paths,
        initial_choice,
        schema: comparison_schema("mapf"),
    })
}

impl MapfDomain {
    const fn agent_count(&self) -> usize {
        self.paths.len()
    }

    fn chosen_path(&self, values: &[i64], agent: usize) -> Option<&Vec<Cell>> {
        let candidates = self.paths.get(agent)?;
        let choice = values.get(agent).copied().unwrap_or(0).max(0);
        let index = usize::try_from(choice)
            .unwrap_or(0)
            .min(candidates.len().saturating_sub(1));
        candidates.get(index)
    }

    /// Agent position at `time`, waiting at the goal after arrival.
    fn position_at(path: &[Cell], time: usize) -> Option<Cell> {
        path.get(time.min(path.len().saturating_sub(1))).copied()
    }

    /// Vertex-plus-edge conflicts per agent pair.
    fn pair_conflicts(&self, values: &[i64], left: usize, right: usize) -> i64 {
        let (Some(left_path), Some(right_path)) = (
            self.chosen_path(values, left),
            self.chosen_path(values, right),
        ) else {
            return 0;
        };
        let horizon = left_path.len().max(right_path.len());
        let mut conflicts = 0_i64;
        for time in 0..horizon {
            let (Some(left_cell), Some(right_cell)) = (
                Self::position_at(left_path, time),
                Self::position_at(right_path, time),
            ) else {
                continue;
            };
            if left_cell == right_cell {
                conflicts = conflicts.saturating_add(1);
            }
            if time > 0 {
                let (Some(left_prev), Some(right_prev)) = (
                    Self::position_at(left_path, time.saturating_sub(1)),
                    Self::position_at(right_path, time.saturating_sub(1)),
                ) else {
                    continue;
                };
                if left_prev == right_cell && right_prev == left_cell && left_prev != left_cell {
                    conflicts = conflicts.saturating_add(1);
                }
            }
        }
        conflicts
    }

    fn agent_conflict_totals(&self, values: &[i64]) -> Vec<i64> {
        let count = self.agent_count();
        let mut totals = vec![0_i64; count];
        for left in 0..count {
            for right in left.saturating_add(1)..count {
                let conflicts = self.pair_conflicts(values, left, right);
                if conflicts > 0 {
                    if let Some(total) = totals.get_mut(left) {
                        *total = total.saturating_add(conflicts);
                    }
                    if let Some(total) = totals.get_mut(right) {
                        *total = total.saturating_add(conflicts);
                    }
                }
            }
        }
        totals
    }

    fn flowtime(&self, values: &[i64]) -> i64 {
        (0..self.agent_count()).fold(0_i64, |total, agent| {
            let length = self
                .chosen_path(values, agent)
                .map_or(0, |path| path.len().saturating_sub(1));
            total.saturating_add(i64::try_from(length).unwrap_or(i64::MAX))
        })
    }
}

impl ComparisonDomain for MapfDomain {
    fn fixture_name(&self) -> &str {
        &self.fixture
    }

    fn entity_prefix(&self) -> &'static str {
        "agent"
    }

    fn entity_count(&self) -> usize {
        self.agent_count()
    }

    fn initial_values(&self) -> Vec<i64> {
        self.initial_choice.clone()
    }

    fn score(&self, values: &[i64]) -> EvaluatedScore {
        let conflicts = self
            .agent_conflict_totals(values)
            .iter()
            .fold(0_i64, |total, agent_total| {
                total.saturating_add(*agent_total)
            })
            .wrapping_shr(1);
        comparison_score(&self.schema, conflicts, self.flowtime(values))
    }

    fn operators(&self) -> Vec<OperatorSpec> {
        vec![
            OperatorSpec {
                id: "most-conflicted-agent",
                static_weight: 3,
                archetype: OperatorArchetype::Targeted,
            },
            OperatorSpec {
                id: "conflict-pair",
                static_weight: 2,
                archetype: OperatorArchetype::Related,
            },
            OperatorSpec {
                id: "random-agents",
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
                let totals = self.agent_conflict_totals(values);
                let (agent, total) = totals
                    .iter()
                    .enumerate()
                    .max_by_key(|(index, total)| (**total, usize::MAX.saturating_sub(*index)))?;
                (*total > 0).then(|| vec![agent])
            }
            1 => {
                let count = self.agent_count();
                for left in 0..count {
                    for right in left.saturating_add(1)..count {
                        if self.pair_conflicts(values, left, right) > 0 {
                            return Some(vec![left, right]);
                        }
                    }
                }
                None
            }
            2 => {
                let mut rng = DeterministicRng::with_stream(
                    seed,
                    format!("{}:random-agents:{iteration}", self.fixture),
                );
                let mut freed = Vec::new();
                for _pick in 0..RANDOM_AGENT_COUNT.min(self.agent_count()) {
                    let Some(agent) = rng.choose_index(self.agent_count()) else {
                        continue;
                    };
                    if !freed.contains(&agent) {
                        freed.push(agent);
                    }
                }
                (!freed.is_empty()).then_some(freed)
            }
            _other => None,
        }
    }

    fn repair(&self, free: &[usize], values: &mut [i64]) {
        // Greedy per freed agent: candidate minimizing (conflicts against the
        // full current selection, path length), ties toward index 0.
        let mut agents: Vec<usize> = free.to_vec();
        agents.sort_unstable();
        agents.dedup();
        for agent in agents {
            let candidate_count = self.paths.get(agent).map_or(1, Vec::len);
            let mut best: Option<((i64, i64), usize)> = None;
            for candidate in 0..candidate_count {
                if let Some(value) = values.get_mut(agent) {
                    *value = i64::try_from(candidate).unwrap_or(0);
                }
                let conflicts = (0..self.agent_count())
                    .filter(|other| *other != agent)
                    .fold(0_i64, |total, other| {
                        total.saturating_add(self.pair_conflicts(
                            values,
                            agent.min(other),
                            agent.max(other),
                        ))
                    });
                let length = self.chosen_path(values, agent).map_or(i64::MAX, |path| {
                    i64::try_from(path.len()).unwrap_or(i64::MAX)
                });
                if best.is_none_or(|(cost, _)| (conflicts, length) < cost) {
                    best = Some(((conflicts, length), candidate));
                }
            }
            if let (Some(value), Some((_, candidate))) = (values.get_mut(agent), best) {
                *value = i64::try_from(candidate).unwrap_or(0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_is_deterministic_with_valid_candidate_paths() {
        let first = generate(61, 12);
        let second = generate(61, 12);
        assert_eq!(first.initial_choice, second.initial_choice);
        assert_eq!(first.paths, second.paths);
        for candidates in &first.paths {
            assert!(!candidates.is_empty(), "every agent needs candidates");
            for path in candidates {
                for step in path.windows(2) {
                    let [from, to] = step else {
                        panic!("windows(2) must yield pairs");
                    };
                    let manhattan = from.0.abs_diff(to.0).saturating_add(from.1.abs_diff(to.1));
                    assert_eq!(manhattan, 1, "paths move one cell per step");
                }
            }
        }
    }

    #[test]
    fn repair_never_increases_the_freed_agents_conflicts() {
        let domain = generate(61, 12);
        let mut values = domain.initial_values();
        let Some(free) = domain.destroy(0, &values, 0, 7) else {
            return; // Conflict-free initial selection; nothing to assert.
        };
        let before = domain.score(&values);
        domain.repair(&free, &mut values);
        let after = domain.score(&values);
        assert!(
            after.score.values().first() <= before.score.values().first(),
            "greedy candidate reassignment must not add conflicts"
        );
    }
}
