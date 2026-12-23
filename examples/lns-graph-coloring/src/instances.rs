// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generated colouring instances.
//!
//! Every instance here is constructed from a rule rather than read from a
//! corpus file, which keeps the fixture free of vendoring and licensing
//! questions and makes each law reproducible from this source alone. The
//! three families are chosen because they stress different things:
//!
//! - **Mycielskians** have a chromatic number known *by construction* —
//!   each step raises it by exactly one while keeping the graph
//!   triangle-free. That gives a hard instance whose answer is not in
//!   doubt, so a law can assert both that `k` colours suffice and that
//!   `k - 1` do not, without a solver in the oracle.
//! - **Queen graphs** carry the n-queens structure into colouring, which
//!   makes them dense and highly symmetric — the shape local search
//!   traditionally finds awkward.
//! - **Erdős–Rényi** graphs are the seeded random family, for laws about
//!   behaviour across many unremarkable instances rather than one
//!   structured one.

use constraint_solver_lns::{DeterministicRng, ReproducibleRng as _};

use crate::Graph;

/// The complete graph on `order` vertices: every pair adjacent, so it
/// needs exactly `order` colours.
///
/// The base case of the Mycielskian ladder, and the simplest instance
/// whose chromatic number is beyond argument.
#[must_use]
pub fn complete(order: usize) -> Graph {
    let edges = (0..order).flat_map(|left| ((left + 1)..order).map(move |right| (left, right)));
    Graph::new(order, edges)
}

/// A cycle on `order` vertices: 2-colourable when the length is even,
/// 3-chromatic when it is odd.
///
/// # Panics
///
/// Panics below three vertices, where "cycle" stops meaning anything.
#[must_use]
pub fn cycle(order: usize) -> Graph {
    assert!(order >= 3, "a cycle needs at least three vertices");
    // The wrap is explicit: this repo bans `%`.
    let edges = (0..order).map(|vertex| {
        let next = if vertex + 1 == order { 0 } else { vertex + 1 };
        (vertex, next)
    });
    Graph::new(order, edges)
}

/// One Mycielskian step.
///
/// Given `G` on vertices `0..n`, the construction adds a shadow `u_i` for
/// every `v_i` and one apex `w`. Each shadow joins the *neighbours* of
/// its original (not the original itself), and the apex joins every
/// shadow. The step raises the chromatic number by exactly one and keeps
/// the graph triangle-free — which is the point: it produces graphs that
/// are hard to colour without containing the obvious reason to be.
///
/// Mycielski, "Sur le coloriage des graphes" (1955).
#[must_use]
pub fn mycielskian(graph: &Graph) -> Graph {
    let order = graph.order();
    let apex = 2 * order;
    let mut edges: Vec<(usize, usize)> = graph.edges().to_vec();
    for vertex in 0..order {
        for &neighbour in graph.neighbours(vertex) {
            // The shadow of `vertex` joins the neighbours of `vertex`.
            edges.push((order + vertex, neighbour));
        }
        edges.push((order + vertex, apex));
    }
    Graph::new(apex + 1, edges)
}

/// The Mycielskian ladder: `steps` applications to a single edge.
///
/// Step 0 is one edge (2-chromatic), step 1 is the 5-cycle (3-chromatic),
/// step 2 is the Grötzsch graph on 11 vertices (4-chromatic), and each
/// further step adds one. The chromatic number is therefore `steps + 2`,
/// known without solving anything.
#[must_use]
pub fn mycielski_ladder(steps: usize) -> Graph {
    let mut graph = complete(2);
    for _ in 0..steps {
        graph = mycielskian(&graph);
    }
    graph
}

/// The chromatic number of [`mycielski_ladder`], by construction.
#[must_use]
pub const fn mycielski_chromatic_number(steps: usize) -> usize {
    steps + 2
}

/// The queen graph on an `side` x `side` board: one vertex per square,
/// adjacent when two squares share a row, a column, or a diagonal.
///
/// Colouring it with `side` colours is exactly the problem of placing
/// `side` non-attacking queens in every colour class at once.
#[must_use]
pub fn queen(side: usize) -> Graph {
    let vertex = |row: usize, column: usize| row * side + column;
    let mut edges = Vec::new();
    for row in 0..side {
        for column in 0..side {
            for other_row in row..side {
                let start = if other_row == row { column + 1 } else { 0 };
                for other_column in start..side {
                    let shares_line = other_row == row || other_column == column;
                    let shares_diagonal = other_row.abs_diff(row) == other_column.abs_diff(column);
                    if shares_line || shares_diagonal {
                        edges.push((vertex(row, column), vertex(other_row, other_column)));
                    }
                }
            }
        }
    }
    Graph::new(side * side, edges)
}

/// A seeded Erdős–Rényi graph: every pair adjacent with probability
/// `percent`/100, drawn from the caller's stream.
///
/// The draw walks pairs in a fixed order and consumes exactly one value
/// per pair, so an instance is a pure function of its seed and the
/// generated family replays exactly.
///
/// # Panics
///
/// Panics above 100 percent, which would describe no distribution.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "a hundred is a nonzero bound by inspection; the alternative is \
              threading a Result through a generator that cannot fail"
)]
pub fn erdos_renyi(order: usize, percent: u64, rng: &mut DeterministicRng) -> Graph {
    assert!(percent <= 100, "a probability cannot exceed one");
    let mut edges = Vec::new();
    for left in 0..order {
        for right in (left + 1)..order {
            let draw = rng
                .choose_u64_below(100)
                .expect("a hundred is a nonzero bound");
            if draw < percent {
                edges.push((left, right));
            }
        }
    }
    Graph::new(order, edges)
}
