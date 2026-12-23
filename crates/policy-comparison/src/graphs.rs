// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic input-graph generators for the tier-B layout fixtures.
//!
//! Two families:
//!
//! - [`rome_like`]: sparse connected graphs matched to the published Rome
//!   corpus statistics (10-100 nodes, |E| ~ 1.35 |V|, near-tree structure).
//!   The real Rome corpus is staged in `benchmarks/public-staged.toml` but
//!   blocked on a `GraphML` parser and would need path-based fixtures the
//!   protocol schema does not model, so tier B uses this seeded
//!   statistics-matched generator instead.
//! - [`scale_free`]: preferential attachment parametric in the attachment
//!   exponent, in integer arithmetic. Attachment weight is
//!   `(degree + 1) ^ (exponent_per_mille / 1000)` evaluated exactly for
//!   multiples of 500 per-mille (square-root steps), covering sublinear
//!   (500), linear Barabasi-Albert (1000), and superlinear (1500, 2000, ...)
//!   regimes.

use constraint_solver_core::{DeterministicRng, ReproducibleRng as _};

/// Rome-corpus edge density in per-mille (|E| ~ 1.35 |V|).
const ROME_EDGE_DENSITY_PER_MILLE: u64 = 1_350;
/// Attachment-exponent granularity (see [`scale_free`]).
pub const ATTACHMENT_STEP_PER_MILLE: u64 = 500;

/// Undirected simple graph with nodes `0..node_count`.
#[derive(Clone, Debug)]
pub struct SparseGraph {
    /// Number of nodes.
    pub node_count: usize,
    /// Undirected edges as `(low, high)` node pairs, no duplicates.
    pub edges: Vec<(usize, usize)>,
}

impl SparseGraph {
    fn has_edge(&self, left: usize, right: usize) -> bool {
        let key = (left.min(right), left.max(right));
        self.edges.contains(&key)
    }

    fn push_edge(&mut self, left: usize, right: usize) {
        if left != right && !self.has_edge(left, right) {
            self.edges.push((left.min(right), left.max(right)));
        }
    }

    /// Node degrees in node order.
    #[must_use]
    pub fn degrees(&self) -> Vec<u64> {
        let mut degrees = vec![0_u64; self.node_count];
        for (left, right) in &self.edges {
            if let Some(degree) = degrees.get_mut(*left) {
                *degree = degree.saturating_add(1);
            }
            if let Some(degree) = degrees.get_mut(*right) {
                *degree = degree.saturating_add(1);
            }
        }
        degrees
    }
}

/// Seeded sparse connected graph with Rome-corpus statistics.
///
/// A uniform random spanning tree (random-parent construction) guarantees
/// connectivity; extra seeded edges top the count up to ~1.35 per node.
pub fn rome_like(instance_seed: u64, node_count: usize) -> SparseGraph {
    let count = node_count.max(2);
    let mut rng = DeterministicRng::with_stream(instance_seed, "tier-b:rome-like-graph");
    let mut graph = SparseGraph {
        node_count: count,
        edges: Vec::new(),
    };
    for node in 1..count {
        let parent = rng
            .choose_index(node)
            .unwrap_or_else(|| node.saturating_sub(1));
        graph.push_edge(parent, node);
    }
    let target = usize::try_from(
        u64::try_from(count)
            .unwrap_or(u64::MAX)
            .saturating_mul(ROME_EDGE_DENSITY_PER_MILLE)
            .checked_div(1_000)
            .unwrap_or(0),
    )
    .unwrap_or(count);
    // Bounded top-up: duplicate/self picks are skipped, not retried forever.
    let mut attempts = 0_usize;
    while graph.edges.len() < target && attempts < count.saturating_mul(8) {
        attempts = attempts.saturating_add(1);
        let (Some(left), Some(right)) = (rng.choose_index(count), rng.choose_index(count)) else {
            break;
        };
        graph.push_edge(left, right);
    }
    graph
}

/// Seeded preferential-attachment graph parametric in the attachment
/// exponent (per-mille, exact for multiples of [`ATTACHMENT_STEP_PER_MILLE`];
/// other values round down to the nearest step).
///
/// Each new node attaches to two existing nodes drawn with weight
/// `(degree + 1) ^ exponent`.
pub fn scale_free(instance_seed: u64, node_count: usize, exponent_per_mille: u64) -> SparseGraph {
    let count = node_count.max(3);
    let mut rng = DeterministicRng::with_stream(instance_seed, "tier-b:scale-free-graph");
    let mut graph = SparseGraph {
        node_count: count,
        edges: Vec::new(),
    };
    graph.push_edge(0, 1);
    graph.push_edge(1, 2);
    for node in 3..count {
        let degrees = graph.degrees();
        let first = weighted_pick(&mut rng, &degrees[..node], exponent_per_mille, None);
        graph.push_edge(first, node);
        let second = weighted_pick(&mut rng, &degrees[..node], exponent_per_mille, Some(first));
        graph.push_edge(second, node);
    }
    graph
}

/// Attachment weight `(degree + 1) ^ (exponent_per_mille / 1000)` in exact
/// integer arithmetic: whole powers multiply, each residual 500 per-mille
/// contributes one floor square root of the base.
fn attachment_weight(degree: u64, exponent_per_mille: u64) -> u128 {
    let base = u128::from(degree.saturating_add(1));
    let whole = exponent_per_mille.checked_div(1_000).unwrap_or(0);
    let half = exponent_per_mille
        .checked_rem(1_000)
        .unwrap_or(0)
        .checked_div(ATTACHMENT_STEP_PER_MILLE)
        .unwrap_or(0);
    let mut weight: u128 = 1;
    for _power in 0..whole {
        weight = weight.saturating_mul(base);
    }
    if half > 0 {
        weight = weight.saturating_mul(base.isqrt().max(1));
    }
    weight.max(1)
}

fn weighted_pick(
    rng: &mut DeterministicRng,
    degrees: &[u64],
    exponent_per_mille: u64,
    exclude: Option<usize>,
) -> usize {
    let weights: Vec<u128> = degrees
        .iter()
        .enumerate()
        .map(|(node, degree)| {
            if exclude == Some(node) {
                0
            } else {
                attachment_weight(*degree, exponent_per_mille)
            }
        })
        .collect();
    let total = weights
        .iter()
        .fold(0_u128, |sum, weight| sum.saturating_add(*weight));
    let Some(total_u64) = u64::try_from(total).ok().filter(|value| *value > 0) else {
        return 0;
    };
    let Some(mut ticket) = rng.choose_u64_below(total_u64).map(u128::from) else {
        return 0;
    };
    for (node, weight) in weights.iter().enumerate() {
        if ticket < *weight {
            return node;
        }
        ticket = ticket.saturating_sub(*weight);
    }
    degrees.len().saturating_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_connected(graph: &SparseGraph) -> bool {
        let mut seen = vec![false; graph.node_count];
        let mut stack = vec![0_usize];
        while let Some(node) = stack.pop() {
            if seen.get(node).copied().unwrap_or(true) {
                continue;
            }
            if let Some(flag) = seen.get_mut(node) {
                *flag = true;
            }
            for (left, right) in &graph.edges {
                if *left == node {
                    stack.push(*right);
                }
                if *right == node {
                    stack.push(*left);
                }
            }
        }
        seen.into_iter().all(|flag| flag)
    }

    #[test]
    fn rome_like_is_deterministic_connected_and_sparse() {
        let first = rome_like(41, 40);
        let second = rome_like(41, 40);
        assert_eq!(first.edges, second.edges);
        assert!(is_connected(&first));
        assert!(first.edges.len() >= 39, "spanning tree edges present");
        assert!(
            first.edges.len() <= 40 * 2,
            "rome-like graphs stay sparse, got {}",
            first.edges.len()
        );
    }

    #[test]
    fn scale_free_exponent_shapes_the_degree_tail() {
        let linear = scale_free(41, 60, 1_000);
        let superlinear = scale_free(41, 60, 2_000);
        assert!(is_connected(&linear));
        assert!(is_connected(&superlinear));
        let linear_max = linear.degrees().into_iter().max().unwrap_or(0);
        let superlinear_max = superlinear.degrees().into_iter().max().unwrap_or(0);
        assert!(
            superlinear_max >= linear_max,
            "superlinear attachment must concentrate degree at least as hard \
             (linear max {linear_max}, superlinear max {superlinear_max})"
        );
    }

    #[test]
    fn attachment_weight_is_exact_at_the_supported_steps() {
        assert_eq!(attachment_weight(3, 0), 1);
        assert_eq!(attachment_weight(3, 500), 2); // isqrt(4)
        assert_eq!(attachment_weight(3, 1_000), 4);
        assert_eq!(attachment_weight(3, 1_500), 8); // 4 * isqrt(4)
        assert_eq!(attachment_weight(3, 2_000), 16);
        assert_eq!(
            attachment_weight(0, 2_000),
            1,
            "zero degree keeps floor weight"
        );
    }
}
