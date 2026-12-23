// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Tier-B compact grid layout fixture (Yoghourdjian-2015 style).
//!
//! Graph nodes are placed on integer grid cells. Hard constraint: one node
//! per cell (colocations are violations, mirroring the diagram-layout
//! checker's node-overlap invariant). The objective is total Manhattan edge
//! length plus the bounding-box half perimeter, so layouts must be both
//! short-edged and compact. Entity slots alternate x/y per node.
//!
//! Two graph families feed this domain: [`crate::graphs::rome_like`] (sparse
//! near-tree corpus statistics) and [`crate::graphs::scale_free`]
//! (preferential attachment, parametric exponent). The diagram-layout
//! checker itself is core test support and not importable here; the
//! colocation invariant is instead pinned by an independent oracle test at
//! the bottom of this module, and no benchmark coverage rows are added (so
//! none can be unchecked).

use constraint_solver_core::{DeterministicRng, EvaluatedScore, ReproducibleRng as _, ScoreSchema};

use crate::archetype::OperatorArchetype;
use crate::graphs::SparseGraph;
use crate::harness::{ComparisonDomain, OperatorSpec};
use crate::scoring::{comparison_schema, comparison_score};

/// Local repair search radius in cells.
const REPAIR_RADIUS: i64 = 2;

/// Which tier-B graph family generated the instance.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GridGraphFamily {
    /// Rome-corpus-statistics sparse graphs.
    RomeLike,
    /// Preferential-attachment graphs (exponent in per-mille).
    ScaleFree {
        /// Attachment exponent in per-mille (500 = sqrt, 1000 = linear).
        exponent_per_mille: u64,
    },
}

/// Generated compact grid layout instance.
#[derive(Clone)]
pub struct GridLayoutDomain {
    fixture: String,
    graph: SparseGraph,
    span: i64,
    initial_positions: Vec<i64>,
    schema: ScoreSchema,
}

/// Generates a seeded instance with `size` nodes from one graph family.
pub fn generate(instance_seed: u64, size: usize, family: GridGraphFamily) -> GridLayoutDomain {
    let graph = match family {
        GridGraphFamily::RomeLike => crate::graphs::rome_like(instance_seed, size),
        GridGraphFamily::ScaleFree { exponent_per_mille } => {
            crate::graphs::scale_free(instance_seed, size, exponent_per_mille)
        }
    };
    let label = match family {
        GridGraphFamily::RomeLike => "rome-like-grid".to_owned(),
        GridGraphFamily::ScaleFree { exponent_per_mille } => {
            format!("scale-free-grid-a{exponent_per_mille}")
        }
    };
    let count = graph.node_count;
    // A grid with at least ceil(1.2 * n) cells: dense enough that a seeded
    // random placement reliably colocates nodes, with guaranteed slack so a
    // colocation-free layout always exists (span is rounded up, never down).
    let target_cells = u64::try_from(count)
        .unwrap_or(u64::MAX)
        .saturating_mul(12)
        .saturating_add(9)
        .checked_div(10)
        .unwrap_or(1)
        .max(4);
    let mut span_cells = target_cells.isqrt().max(2);
    if span_cells.saturating_mul(span_cells) < target_cells {
        span_cells = span_cells.saturating_add(1);
    }
    let span = i64::try_from(span_cells).unwrap_or(2);
    let mut rng = DeterministicRng::with_stream(instance_seed, "tier-b:grid-placement");
    let mut initial_positions = Vec::with_capacity(count.saturating_mul(2));
    for _node in 0..count {
        let span_u64 = u64::try_from(span).unwrap_or(2);
        let x = rng.choose_u64_below(span_u64).unwrap_or(0);
        let y = rng.choose_u64_below(span_u64).unwrap_or(0);
        initial_positions.push(i64::try_from(x).unwrap_or(0));
        initial_positions.push(i64::try_from(y).unwrap_or(0));
    }
    GridLayoutDomain {
        fixture: format!("tier-b:{label}:n{count}"),
        graph,
        span,
        initial_positions,
        schema: comparison_schema("grid-layout"),
    }
}

impl GridLayoutDomain {
    const fn node_count(&self) -> usize {
        self.graph.node_count
    }

    fn position(values: &[i64], node: usize) -> Option<(i64, i64)> {
        let x = values.get(node.saturating_mul(2))?;
        let y = values.get(node.saturating_mul(2).saturating_add(1))?;
        Some((*x, *y))
    }

    fn node_slots(node: usize) -> Vec<usize> {
        vec![
            node.saturating_mul(2),
            node.saturating_mul(2).saturating_add(1),
        ]
    }

    /// Count of node pairs sharing one grid cell.
    fn colocations(&self, values: &[i64]) -> i64 {
        let count = self.node_count();
        let mut total = 0_i64;
        for left in 0..count {
            for right in left.saturating_add(1)..count {
                if Self::position(values, left).is_some()
                    && Self::position(values, left) == Self::position(values, right)
                {
                    total = total.saturating_add(1);
                }
            }
        }
        total
    }

    fn edge_length(values: &[i64], left: usize, right: usize) -> i64 {
        let (Some((left_x, left_y)), Some((right_x, right_y))) =
            (Self::position(values, left), Self::position(values, right))
        else {
            return 0;
        };
        i64::try_from(
            left_x
                .abs_diff(right_x)
                .saturating_add(left_y.abs_diff(right_y)),
        )
        .unwrap_or(i64::MAX)
    }

    fn total_edge_length(&self, values: &[i64]) -> i64 {
        self.graph.edges.iter().fold(0_i64, |total, (left, right)| {
            total.saturating_add(Self::edge_length(values, *left, *right))
        })
    }

    /// Bounding-box half perimeter (compactness term).
    fn half_perimeter(&self, values: &[i64]) -> i64 {
        let mut min_x = i64::MAX;
        let mut max_x = i64::MIN;
        let mut min_y = i64::MAX;
        let mut max_y = i64::MIN;
        for node in 0..self.node_count() {
            let Some((x, y)) = Self::position(values, node) else {
                continue;
            };
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        if min_x > max_x {
            return 0;
        }
        i64::try_from(max_x.abs_diff(min_x).saturating_add(max_y.abs_diff(min_y)))
            .unwrap_or(i64::MAX)
    }

    /// Sum of incident edge lengths per node (layout stress).
    fn node_stress(&self, values: &[i64]) -> Vec<i64> {
        let mut stress = vec![0_i64; self.node_count()];
        for (left, right) in &self.graph.edges {
            let length = Self::edge_length(values, *left, *right);
            if let Some(total) = stress.get_mut(*left) {
                *total = total.saturating_add(length);
            }
            if let Some(total) = stress.get_mut(*right) {
                *total = total.saturating_add(length);
            }
        }
        stress
    }

    fn colocated_partner(&self, values: &[i64], node: usize) -> Option<usize> {
        (0..self.node_count()).find(|other| {
            *other != node
                && Self::position(values, node).is_some()
                && Self::position(values, node) == Self::position(values, *other)
        })
    }

    /// Places one node at the candidate cell minimizing (colocations with
    /// others, incident edge length), scanning a local window plus cells
    /// adjacent to each graph neighbor.
    fn place_node(&self, node: usize, values: &mut [i64]) {
        let x_slot = node.saturating_mul(2);
        let y_slot = x_slot.saturating_add(1);
        let Some((current_x, current_y)) = Self::position(values, node) else {
            return;
        };
        let mut candidates = Vec::new();
        for dx in -REPAIR_RADIUS..=REPAIR_RADIUS {
            for dy in -REPAIR_RADIUS..=REPAIR_RADIUS {
                candidates.push((
                    (current_x.saturating_add(dx)).clamp(0, self.span.saturating_sub(1)),
                    (current_y.saturating_add(dy)).clamp(0, self.span.saturating_sub(1)),
                ));
            }
        }
        for (left, right) in &self.graph.edges {
            let neighbor = if *left == node {
                Some(*right)
            } else if *right == node {
                Some(*left)
            } else {
                None
            };
            let Some(neighbor_node) = neighbor else {
                continue;
            };
            let Some((nx, ny)) = Self::position(values, neighbor_node) else {
                continue;
            };
            for (dx, dy) in [(0, 1), (0, -1), (1, 0), (-1, 0)] {
                candidates.push((
                    (nx.saturating_add(dx)).clamp(0, self.span.saturating_sub(1)),
                    (ny.saturating_add(dy)).clamp(0, self.span.saturating_sub(1)),
                ));
            }
        }
        let mut best: Option<(i64, i64, (i64, i64))> = None;
        for (candidate_x, candidate_y) in candidates {
            if let Some(slot) = values.get_mut(x_slot) {
                *slot = candidate_x;
            }
            if let Some(slot) = values.get_mut(y_slot) {
                *slot = candidate_y;
            }
            let colocated_count = (0..self.node_count())
                .filter(|other| {
                    *other != node
                        && Self::position(values, *other) == Some((candidate_x, candidate_y))
                })
                .count();
            let colocated = i64::try_from(colocated_count).unwrap_or(i64::MAX);
            let stress = self.node_stress(values).get(node).copied().unwrap_or(0);
            if best.is_none_or(|(overlap, length, _)| (colocated, stress) < (overlap, length)) {
                best = Some((colocated, stress, (candidate_x, candidate_y)));
            }
        }
        if let Some((_, _, (best_x, best_y))) = best {
            if let Some(slot) = values.get_mut(x_slot) {
                *slot = best_x;
            }
            if let Some(slot) = values.get_mut(y_slot) {
                *slot = best_y;
            }
        }
    }
}

impl ComparisonDomain for GridLayoutDomain {
    fn fixture_name(&self) -> &str {
        &self.fixture
    }

    fn entity_prefix(&self) -> &'static str {
        "node-slot"
    }

    fn entity_count(&self) -> usize {
        self.initial_positions.len()
    }

    fn initial_values(&self) -> Vec<i64> {
        self.initial_positions.clone()
    }

    fn score(&self, values: &[i64]) -> EvaluatedScore {
        comparison_score(
            &self.schema,
            self.colocations(values),
            self.total_edge_length(values)
                .saturating_add(self.half_perimeter(values)),
        )
    }

    fn operators(&self) -> Vec<OperatorSpec> {
        vec![
            OperatorSpec {
                id: "max-stress-node",
                static_weight: 2,
                archetype: OperatorArchetype::Targeted,
            },
            OperatorSpec {
                id: "colocated-pair",
                static_weight: 3,
                archetype: OperatorArchetype::Related,
            },
            OperatorSpec {
                id: "random-node",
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
                let stress = self.node_stress(values);
                let (node, worst) = stress
                    .iter()
                    .enumerate()
                    .max_by_key(|(index, total)| (**total, usize::MAX.saturating_sub(*index)))?;
                (*worst > 0).then(|| Self::node_slots(node))
            }
            1 => (0..self.node_count()).find_map(|node| {
                self.colocated_partner(values, node).map(|partner| {
                    let mut slots = Self::node_slots(node);
                    slots.extend(Self::node_slots(partner));
                    slots
                })
            }),
            2 => {
                let mut rng = DeterministicRng::with_stream(
                    seed,
                    format!("{}:random-node:{iteration}", self.fixture),
                );
                rng.choose_index(self.node_count()).map(Self::node_slots)
            }
            _other => None,
        }
    }

    fn repair(&self, free: &[usize], values: &mut [i64]) {
        // Every destroy operator frees complete (x, y) slot pairs, so
        // replacing each touched node never mutates a non-freed slot.
        let mut nodes: Vec<usize> = free.iter().map(|slot| slot.wrapping_shr(1)).collect();
        nodes.sort_unstable();
        nodes.dedup();
        for node in nodes {
            self.place_node(node, values);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pairs within one run of equal cells: `run * (run - 1) / 2`.
    fn pairs_in_run(run: i64) -> i64 {
        run.saturating_mul(run.saturating_sub(1)).wrapping_shr(1)
    }

    /// Independent colocation oracle mirroring the diagram-layout checker's
    /// node-overlap invariant: unit grid cells overlap exactly when equal.
    fn oracle_colocations(values: &[i64]) -> i64 {
        let mut cells: Vec<(i64, i64)> = values
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| pair.into())
            .collect();
        cells.sort_unstable();
        let mut total = 0_i64;
        let mut run = 1_i64;
        for index in 1..cells.len() {
            if cells.get(index) == cells.get(index.saturating_sub(1)) {
                run = run.saturating_add(1);
            } else {
                total = total.saturating_add(pairs_in_run(run));
                run = 1;
            }
        }
        total.saturating_add(pairs_in_run(run))
    }

    #[test]
    fn violations_match_the_independent_overlap_oracle() {
        for family in [
            GridGraphFamily::RomeLike,
            GridGraphFamily::ScaleFree {
                exponent_per_mille: 1_000,
            },
        ] {
            let domain = generate(51, 36, family);
            let values = domain.initial_values();
            assert_eq!(
                domain.colocations(&values),
                oracle_colocations(&values),
                "domain violations must match the checker-style overlap oracle"
            );
        }
    }

    #[test]
    fn generation_is_deterministic_and_positions_stay_on_the_grid() {
        let first = generate(51, 36, GridGraphFamily::RomeLike);
        let second = generate(51, 36, GridGraphFamily::RomeLike);
        assert_eq!(first.initial_positions, second.initial_positions);
        for &[x, y] in first.initial_positions.as_chunks::<2>().0 {
            assert!(x >= 0 && x < first.span);
            assert!(y >= 0 && y < first.span);
        }
    }

    #[test]
    fn the_grid_always_has_slack_beyond_one_cell_per_node() {
        for count in [2_usize, 9, 36, 50, 100] {
            let domain = generate(51, count, GridGraphFamily::RomeLike);
            let span = u64::try_from(domain.span).unwrap_or(0);
            let cells = span.saturating_mul(span);
            assert!(
                cells > u64::try_from(domain.node_count()).unwrap_or(u64::MAX),
                "span {span} gives {cells} cells for {count} nodes; the \
                 one-node-per-cell constraint must stay satisfiable"
            );
        }
    }

    #[test]
    fn repairing_a_colocated_pair_does_not_add_violations() {
        let domain = generate(51, 36, GridGraphFamily::RomeLike);
        let mut values = domain.initial_values();
        let Some(free) = domain.destroy(1, &values, 0, 7) else {
            return; // No colocation in this instance; nothing to assert.
        };
        let before = domain.colocations(&values);
        domain.repair(&free, &mut values);
        assert!(
            domain.colocations(&values) <= before,
            "repairing a colocated pair must not add colocations"
        );
    }
}
