// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Frozen graph-colouring study cells built by the existing domain authority.

use constraint_solver_example_lns_graph_coloring::instances::{erdos_renyi, queen};
use constraint_solver_example_lns_graph_coloring::{Graph, GraphColouring, monochrome_start};
use constraint_solver_lns::DeterministicRng;

use crate::manifest::{FixtureDeclaration, FixtureInputs, InitialAssignment};

/// One realized colouring instance and its complete start.
pub struct ColouringCase {
    /// Search problem.
    pub problem: GraphColouring,
    /// Monochrome start shared by arms.
    pub initial: Vec<u8>,
    /// Complete readable declaration.
    pub declaration: FixtureDeclaration,
}

impl ColouringCase {
    /// Returns the direct structural inputs represented by this case.
    #[must_use]
    pub fn inputs(&self) -> FixtureInputs {
        FixtureInputs {
            declaration: self.declaration.clone(),
            initial_assignment: InitialAssignment::GraphColours(self.initial.clone()),
        }
    }
}

/// Frozen dense Q(5) cell.
#[must_use]
pub fn queen_five() -> ColouringCase {
    build(queen(5), 5)
}

/// Frozen sparse cell paired with a search seed by index `0..50`.
#[must_use]
pub fn sparse(index: u64) -> ColouringCase {
    assert!(index < 50, "the frozen sparse corpus has fifty cells");
    let mut instance_rng = DeterministicRng::new(10_000_u64.saturating_add(index));
    build(erdos_renyi(24, 25, &mut instance_rng), 5)
}

fn build(graph: Graph, colours: u8) -> ColouringCase {
    let initial = monochrome_start(graph.order());
    let declaration = FixtureDeclaration::GraphColouring {
        order: graph.order(),
        edges: graph.edges().to_vec(),
        colours,
    };
    ColouringCase {
        problem: GraphColouring::new(graph, colours),
        initial,
        declaration,
    }
}
